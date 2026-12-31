/* Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/* The other side of the first run of the UMP (Universal MIDI (Musical Instrument Digital Interface) Packet) port: a
 * second implementation, written against alsa-lib (Advanced Linux Sound Architecture library) alone and with its own
 * packet code. It is a sequencer client in the MIDI 2.0 Protocol that joins the named client both ways, asks it what a
 * MIDI 2.0 host asks, and prints each answer as one line. test/ump/run.sh reads the lines.
 *
 *   ump_peer "<client name of the device>"
 *
 * Lines: `sequencer endpoint …` and `sequencer block …` (what the sequencer was told), `packet <words>` (each packet
 * that arrives), `message <bytes>` (each System Exclusive message put together again), `step <what>`.
 */
#include <alsa/asoundlib.h>
#include <alsa/ump.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <time.h>

static snd_seq_t *sequencer;
static int own_port;
static unsigned char gathered[70000];
static size_t gathered_length;

static double seconds_now(void) {
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return (double)now.tv_sec + (double)now.tv_nsec / 1e9;
}

static int words_of(uint32_t first) {
    switch (first >> 28) {
    case 0x0: case 0x1: case 0x2: case 0x6: case 0x7: return 1;
    case 0x3: case 0x4: case 0x8: case 0x9: case 0xa: return 2;
    case 0xb: case 0xc: return 3;
    default: return 4;
    }
}

static void send_packet(const uint32_t *words, int count) {
    snd_seq_ump_event_t event;
    memset(&event, 0, sizeof event);
    snd_seq_ev_set_ump(&event);
    snd_seq_ev_set_source(&event, own_port);
    snd_seq_ev_set_subs(&event);
    snd_seq_ev_set_direct(&event);
    memcpy(event.ump, words, (size_t)count * sizeof(uint32_t));
    int result = snd_seq_ump_event_output_direct(sequencer, &event);
    if (result < 0) printf("send failed %s\n", snd_strerror(result));
}

/* One System Exclusive message (without F0 and F7) as packets of message type 3, six bytes in each. */
static void send_system_exclusive(const unsigned char *data, size_t length) {
    size_t sent = 0;
    do {
        size_t count = length - sent > 6 ? 6 : length - sent;
        int first_piece = sent == 0, last_piece = sent + count == length;
        uint32_t status = first_piece ? (last_piece ? 0 : 1) : (last_piece ? 3 : 2);
        unsigned char piece[6] = {0};
        memcpy(piece, data + sent, count);
        uint32_t words[2] = {
            0x30000000u | status << 20 | (uint32_t)count << 16 | (uint32_t)piece[0] << 8 | piece[1],
            (uint32_t)piece[2] << 24 | (uint32_t)piece[3] << 16 | (uint32_t)piece[4] << 8 | piece[5],
        };
        send_packet(words, 2);
        sent += count;
    } while (sent < length);
}

static void take_system_exclusive(const uint32_t *words) {
    uint32_t status = (words[0] >> 20) & 15, count = (words[0] >> 16) & 15;
    unsigned char piece[6] = {(unsigned char)(words[0] >> 8), (unsigned char)words[0], (unsigned char)(words[1] >> 24), (unsigned char)(words[1] >> 16), (unsigned char)(words[1] >> 8), (unsigned char)words[1]};
    if (status <= 1) gathered_length = 0;
    if (count > 6 || gathered_length + count > sizeof gathered) return;
    memcpy(gathered + gathered_length, piece, count);
    gathered_length += count;
    if (status == 0 || status == 3) {
        printf("message F0");
        for (size_t place = 0; place < gathered_length; place++) printf(" %02X", gathered[place]);
        printf(" F7\n");
    }
}

/* Prints what arrives for `seconds`. */
static void listen_for(double seconds) {
    double until = seconds_now() + seconds;
    while (seconds_now() < until) {
        while (snd_seq_event_input_pending(sequencer, 1) > 0) {
            snd_seq_ump_event_t *event = NULL;
            if (snd_seq_ump_event_input(sequencer, &event) < 0 || !event) break;
            if (!snd_seq_ev_is_ump(event)) continue;
            int count = words_of(event->ump[0]);
            printf("packet");
            for (int place = 0; place < count; place++) printf(" %08X", event->ump[place]);
            printf("\n");
            if (event->ump[0] >> 28 == 0x3) take_system_exclusive(event->ump);
        }
        struct timespec pause = {0, 5000000};
        nanosleep(&pause, NULL);
    }
    fflush(stdout);
}

static void print_sequencer_information(int client) {
    snd_ump_endpoint_info_t *endpoint;
    snd_ump_block_info_t *block;
    snd_ump_endpoint_info_alloca(&endpoint);
    snd_ump_block_info_alloca(&block);
    int result = snd_seq_get_ump_endpoint_info(sequencer, client, endpoint);
    if (result < 0) {
        printf("sequencer endpoint none (%s)\n", snd_strerror(result));
    } else {
        printf("sequencer endpoint name=\"%s\" product=\"%s\" manufacturer=%06X version=%04X blocks=%u capabilities=%04X protocol=%04X flags=%X\n",
               snd_ump_endpoint_info_get_name(endpoint), snd_ump_endpoint_info_get_product_id(endpoint), snd_ump_endpoint_info_get_manufacturer_id(endpoint),
               snd_ump_endpoint_info_get_version(endpoint), snd_ump_endpoint_info_get_num_blocks(endpoint), snd_ump_endpoint_info_get_protocol_caps(endpoint),
               snd_ump_endpoint_info_get_protocol(endpoint), snd_ump_endpoint_info_get_flags(endpoint));
    }
    result = snd_seq_get_ump_block_info(sequencer, client, 0, block);
    if (result < 0) {
        printf("sequencer block none (%s)\n", snd_strerror(result));
    } else {
        printf("sequencer block name=\"%s\" active=%u first_group=%u groups=%u direction=%u capability_inquiry=%u\n",
               snd_ump_block_info_get_name(block), snd_ump_block_info_get_active(block), snd_ump_block_info_get_first_group(block),
               snd_ump_block_info_get_num_groups(block), snd_ump_block_info_get_direction(block), snd_ump_block_info_get_midi_ci_version(block));
    }
    snd_seq_client_info_t *information;
    snd_seq_client_info_alloca(&information);
    if (snd_seq_get_any_client_info(sequencer, client, information) >= 0) printf("sequencer client version=%d\n", snd_seq_client_info_get_midi_version(information));
    fflush(stdout);
}

int main(int argument_count, char **arguments) {
    if (argument_count < 2) {
        fprintf(stderr, "usage: %s <client name of the device>\n", arguments[0]);
        return 2;
    }
    if (snd_seq_open(&sequencer, "default", SND_SEQ_OPEN_DUPLEX, SND_SEQ_NONBLOCK) < 0) { printf("no sequencer\n"); return 1; }
    if (snd_seq_set_client_midi_version(sequencer, SND_SEQ_CLIENT_UMP_MIDI_2_0) < 0) { printf("no packet sequencer\n"); return 1; }
    snd_seq_set_client_name(sequencer, "WBS XTM MIDI UMP PEER");
    own_port = snd_seq_create_simple_port(sequencer, "peer", SND_SEQ_PORT_CAP_READ | SND_SEQ_PORT_CAP_SUBS_READ | SND_SEQ_PORT_CAP_WRITE | SND_SEQ_PORT_CAP_SUBS_WRITE, SND_SEQ_PORT_TYPE_MIDI_GENERIC | SND_SEQ_PORT_TYPE_APPLICATION);
    int device = -1;
    snd_seq_client_info_t *information;
    snd_seq_client_info_alloca(&information);
    snd_seq_client_info_set_client(information, -1);
    while (snd_seq_query_next_client(sequencer, information) >= 0) {
        if (strcmp(snd_seq_client_info_get_name(information), arguments[1]) == 0) device = snd_seq_client_info_get_client(information);
    }
    if (device < 0) { printf("no client %s\n", arguments[1]); return 1; }
    if (snd_seq_connect_to(sequencer, own_port, device, 0) < 0 || snd_seq_connect_from(sequencer, own_port, device, 0) < 0) { printf("not joined\n"); return 1; }
    printf("step joined client %d\n", device);
    print_sequencer_information(device);

    printf("step endpoint discovery\n");
    uint32_t endpoint_discovery[4] = {0xF0000101u, 0x1F, 0, 0};
    send_packet(endpoint_discovery, 4);
    listen_for(0.5);

    printf("step function block discovery\n");
    uint32_t block_discovery[4] = {0xF010FF03u, 0, 0, 0};
    send_packet(block_discovery, 4);
    listen_for(0.5);

    printf("step capability inquiry discovery\n");
    /* MIDI-CI (MIDI Capability Inquiry) Discovery, message version 2, from the identifier 01 02 03 04 to everyone:
       manufacturer 7D 00 00, no family, model or revision, property exchange and profiles, 512 bytes, output path 5 */
    static const unsigned char discovery[] = {0x7E, 0x7F, 0x0D, 0x70, 0x02, 0x01, 0x02, 0x03, 0x04, 0x7F, 0x7F, 0x7F, 0x7F,
                                              0x7D, 0x00, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0x0C, 0x00, 0x04, 0x00, 0x00, 0x05};
    send_system_exclusive(discovery, sizeof discovery);
    listen_for(0.7);

    printf("step ask for the MIDI 2.0 Protocol\n");
    uint32_t configuration_request[4] = {0xF0050200u, 0, 0, 0};
    send_packet(configuration_request, 4);
    listen_for(0.5);
    print_sequencer_information(device);

    printf("step control change with 32 bits\n");
    /* MIDI channel 1, controller 10 (PAN), a little right of the centre: a value that 7 bits cannot say */
    uint32_t control_change[2] = {0x40B00A00u, 0x80400000u};
    send_packet(control_change, 2);
    listen_for(0.5);

    printf("step listen for the console\n");
    listen_for(3.0);

    printf("step ask for the MIDI 1.0 Protocol\n");
    configuration_request[0] = 0xF0050100u;
    send_packet(configuration_request, 4);
    listen_for(0.5);
    print_sequencer_information(device);
    printf("step done\n");
    snd_seq_close(sequencer);
    return 0;
}
