/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * MIDI (Musical Instrument Digital Interface) 2.0, a tab of the discovery view (its key is in NMOS (Networked Media Open Specifications)): BROWSER (every device), TREE (bucket, module),
 * GENERATOR (send a message) and ANALYZER (every message as text). The Tap does the work (GET / POST /api/midi2).
 */

import './midi2.css';
import { ShownTimer } from '../../src/modules/visible-loop';
import { tapBase } from '../../src/core/tap-base';
import { escapeMarkup } from '../../src/core/escape-markup';

const MODEL = 'M5202';
const DAEMON = tapBase();

interface Device { unique: string; bucket: string; bucket_identifier: number; module: string; module_identifier: number; port?: string; manufacturer?: string; identical?: boolean; followers?: number; parameters?: number }
interface Status { running: boolean; control: boolean; own: Device[]; heard: Device[]; manufacturer_identifier?: number[] }
interface Log { next: number; rows: { count: number; way: string; text: string }[] }


/** A number as `count` bytes of 7 bits, the low byte first. */
const split = (value: number, count: number) => Array.from({ length: count }, (_, place) => (value >> (7 * place)) & 127);

/** A capability inquiry message as hexadecimal words. */
function message(kind: number, destination: number, data: number[]): string {
  // the generator's own MUID (MIDI Unique Identifier)
  const source = 0x0123456;
  return [0xf0, 0x7e, 0x7f, 0x0d, kind, 2, ...split(source, 4), ...split(destination, 4), ...data, 0xf7].map((byte) => byte.toString(16).padStart(2, '0')).join(' ').toUpperCase();
}

/** The data of a one-chunk Get of a resource. */
function get(resource: string): number[] {
  const header = [...JSON.stringify({ resource })].map((character) => character.charCodeAt(0));
  return [1, ...split(header.length, 2), ...header, ...split(1, 2), ...split(1, 2), ...split(0, 2)];
}

export class Midi2View {
  private status: Status | null = null;
  private since = 0;

  constructor(private element: HTMLElement) {}

  build(): this {
    const top = `<div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div>`;
    const module = (name: string, does: string, body: string) =>
      `<section class="dv-m498 midi2-${name}" data-rack-group="MIDI 2.0" data-rack-units="4" style="--rack-units:4" aria-label="MIDI 2.0 ${does}">${top}<div class="wbs-mod-does">${does}</div><div class="midi2-card">${body}</div><i class="dv-screw dv-screw-bottom"></i></section>`;
    this.element.innerHTML =
      module('browser', 'BROWSER', `<div><button type="button" class="wbs-key dv-key" data-midi2="discover">DISCOVER</button> <button type="button" class="wbs-key dv-key" data-midi2="control" aria-pressed="false">CONTROL</button></div>
        <label class="midi2-field">FIND<input data-midi2-find spellcheck="false" autocomplete="off"></label><div data-midi2-count></div><div data-midi2-list></div>`)
      + module('tree', 'TREE', '<div data-midi2-tree></div>')
      + module('generator', 'GENERATOR', `<label class="midi2-field">TO<input data-midi2-to placeholder="a device in the BROWSER, or empty: all" spellcheck="false"></label>
        <div><button type="button" class="wbs-key dv-key" data-midi2="inquiry">DISCOVERY</button> <button type="button" class="wbs-key dv-key" data-midi2="profiles">PROFILES</button> <button type="button" class="wbs-key dv-key" data-midi2="state">GET STATE</button></div>
        <label class="midi2-field">MESSAGE<textarea data-midi2-bytes rows="4" spellcheck="false"></textarea></label>
        <div><button type="button" class="wbs-key dv-key" data-midi2="send">SEND</button></div><div data-midi2-sent></div>`)
      + module('analyzer', 'ANALYZER', '<div><button type="button" class="wbs-key dv-key" data-midi2="clear">CLEAR</button></div><pre data-midi2-log></pre>');
    this.element.addEventListener('click', (clickEvent) => this.click(clickEvent.target as HTMLElement));
    new ShownTimer(2000, () => this.poll()).watch(this.find('.midi2-browser'));
    new ShownTimer(500, () => this.pollLog()).watch(this.find('.midi2-analyzer'));
    return this;
  }

  private find<Found extends HTMLElement>(selector: string): Found { return this.element.querySelector<Found>(selector)!; }

  private post(body: unknown): void {
    const sent = this.find('[data-midi2-sent]');
    fetch(`${DAEMON}/api/midi2`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      .then(async (response) => {
        const reply = await response.json();
        if (!response.ok) throw new Error(reply.error);
        sent.textContent = '';
        this.render(reply);
      })
      .catch((failure) => { sent.textContent = String(failure.message ?? failure); });
  }

  private poll(): void {
    fetch(`${DAEMON}/api/midi2`, { cache: 'no-store' })
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((status: Status) => this.render(status))
      .catch(() => { this.find('[data-midi2-count]').textContent = 'NO TAP'; });
  }

  private pollLog(): void {
    fetch(`${DAEMON}/api/midi2/log?since=${this.since}`, { cache: 'no-store' })
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((log: Log) => {
        this.since = log.next;
        if (!log.rows.length) return;
        const strip = this.find('[data-midi2-log]');
        strip.textContent = `${strip.textContent}${log.rows.map((row) => `${row.way.padEnd(3)} ${row.text}\n`).join('')}`.split('\n').slice(-300).join('\n');
        strip.scrollTop = strip.scrollHeight;
      })
      .catch(() => {});
  }

  private click(target: HTMLElement): void {
    const chosen = target.closest<HTMLElement>('[data-midi2-unique]')?.dataset.midi2Unique;
    if (chosen) { this.find<HTMLInputElement>('[data-midi2-to]').value = chosen; return; }
    const key = target.closest<HTMLElement>('[data-midi2]')?.dataset.midi2;
    const to = parseInt(this.find<HTMLInputElement>('[data-midi2-to]').value, 16);
    const destination = Number.isNaN(to) ? 0x0fffffff : to;
    const bytes = this.find<HTMLTextAreaElement>('[data-midi2-bytes]');
    if (key === 'discover') this.post({ discover: true });
    else if (key === 'control' && this.status) this.post({ control: !this.status.control });
    // identity of the generator: the Tap's manufacturer identifier (a Tap that does not say it is an older one, with the
    // development identifier), profiles and property exchange, 4096 bytes, path 0
    else if (key === 'inquiry') bytes.value = message(0x70, destination, [...(this.status?.manufacturer_identifier ?? [0x7d, 0, 0]), 0, 0, 0, 0, 0, 0, 0, 0, 0x0c, ...split(4096, 4), 0]);
    else if (key === 'profiles') bytes.value = message(0x20, destination, []);
    else if (key === 'state') bytes.value = message(0x34, destination, get('State'));
    else if (key === 'send') this.post({ send: bytes.value });
    else if (key === 'clear') this.find('[data-midi2-log]').textContent = '';
  }

  private render(status: Status): void {
    this.status = status;
    const control = this.find('[data-midi2="control"]');
    control.classList.toggle('dv-on', status.control);
    control.setAttribute('aria-pressed', String(status.control));
    const words = this.find<HTMLInputElement>('[data-midi2-find]').value.toLowerCase();
    const all = [...status.heard, ...status.own].filter((device) => `${device.unique} ${device.bucket} ${device.module} ${device.port ?? 'this tap'}`.toLowerCase().includes(words));
    this.find('[data-midi2-count]').textContent = `${status.running ? '' : 'NOT RUNNING · '}${status.own.length} OWN · ${status.heard.length} HEARD`;
    const line = (device: Device) => `<button type="button" class="midi2-row" data-midi2-unique="${device.unique}" title="bucket ${device.bucket_identifier} · module ${device.module_identifier}">
      <span>${device.unique}</span><span>${escapeMarkup(device.bucket || device.bucket_identifier)}</span><span>${escapeMarkup(device.module || device.module_identifier)}</span><span>${escapeMarkup(device.port ?? 'THIS TAP')}${device.identical ? ' · FOLLOWED' : ''}</span></button>`;
    this.find('[data-midi2-list]').innerHTML = all.slice(0, 200).map(line).join('');
    const buckets = new Map<string, Device[]>();
    for (const device of all) {
      const bucket = device.bucket || `bucket ${device.bucket_identifier}`;
      buckets.set(bucket, [...(buckets.get(bucket) ?? []), device]);
    }
    const tree = this.find('[data-midi2-tree]');
    const open = new Set([...tree.querySelectorAll<HTMLElement>('details[open]')].map((branch) => branch.dataset.bucket));
    tree.innerHTML = [...buckets].sort().map(([bucket, devices]) =>
      `<details data-bucket="${escapeMarkup(bucket)}"${open.has(bucket) ? ' open' : ''}><summary>${escapeMarkup(bucket)} · ${devices.length}</summary>${devices.map(line).join('')}</details>`).join('');
  }
}
