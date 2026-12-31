/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * MIDI (Musical Instrument Digital Interface), a tab of CONTROL: the faces of the TAP's MIDI layer and of the MIDI ANALYZER.
 *
 * Why: the user asked for it (user, 2026-12-12: "this midi stuff now moves to the control modules"; "All of these
 * conversions and hand offs should be there", in the TAP; "all the modules do is control the tap portions that drive
 * it"; "the midi needs an analyzer as well"). The TAP does the work (this repository's rust/: GET / POST /api/midi and
 * /api/midi/analyzer). These two modules only show and set it.
 *
 * - MIDI: ON, INPUT, OUTPUT, MAP (WBS (Ward-Beck Systems) CC (Control Change) | Mackie HUI (Human User Interface)),
 *   BANK; the map and the TAP's last log lines. The TAP's own ports, "WBS XTM MIDI", are there while it is on.
 * - CONSOLE 1: the INPUT and OUTPUT port of the Softube Console 1 and of the Console 1 Fader, the two surfaces of
 *   the TAP (GET / POST /api/console1), and whether each is open. No port is picked at first.
 * - MIDI ANALYZER: 16 channel lamps (click one: only that channel), PORT, filter keys NOTE CC PB PC SYSEX CLOCK,
 *   PAUSE, CLEAR, the stuck notes, and each message decoded on the paper strip with what the XTM (Ward-Beck XTM
 *   console) did.
 *
 * The face polls only while it is shown. Used by the XTM's src/views/discovery-view.ts (the MIDI tab of CONTROL).
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { tapBase } from '../../src/core/tap-base';
import { CHANNELS } from '../../src/modules/console-size';
import { stepHtml, paintStep, stepScreenClick, type StepOption } from '../../src/views/xtm/lib/dot-step';
import { escapeMarkup } from '../../src/core/escape-markup';

/** The model number on both faces (the words at the foot tell them apart). Why: hold it for the module's board. */
const MODEL = 'M5202';
/** The TAP's address. Why: the face reads and sets the TAP's MIDI layer. */
const DAEMON = tapBase();
/** The poll period of the MIDI module (milliseconds). Why: the settings and the port lists change slowly. */
const POLL_MILLISECONDS = 1000;
/** The poll period of the analyzer (milliseconds). Why: the strip and the lamps must follow the traffic. */
const ANALYZER_POLL_MILLISECONDS = 250;
/** The rows kept on the strip (the TAP keeps five minutes). Why: the page must stay small. */
const STRIP_ROWS = 400;
/** A channel lamp stays lit this long after its last message (microseconds). Why: one short message must show. */
const LIT_MICROSECONDS = 300_000;
/** The pick lists that are rings: a red two-row screen with BACK / NEXT (the setting-rings rule; user, 2026-12-13:
 * "SCALE RULE!": the faces as large as the module, as the SETTINGS modules). Their <select> stays, hidden. */
const RINGS = ['midiIn', 'midiOut', 'midiMap', 'midiBank', 'midiAnPort', 'midiStripIn', 'midiStripOut', 'midiFaderIn', 'midiFaderOut'];

/** The Console 1 pick lists: (identifier, unit, side, label). Why: build, paint and change read one table. */
const CONSOLE1_PICKS: [string, 'strip' | 'fader', 'in' | 'out', string][] = [
  ['midiStripIn', 'strip', 'in', 'Console 1 input'], ['midiStripOut', 'strip', 'out', 'Console 1 output'],
  ['midiFaderIn', 'fader', 'in', 'Fader input'], ['midiFaderOut', 'fader', 'out', 'Fader output'],
];

/** The analyzer's filter keys: (key, label). Why: build makes one key for each. */
const KINDS: [string, string][] = [['note', 'NOTE'], ['cc', 'CC'], ['pb', 'PB'], ['pc', 'PC'], ['sysex', 'SYSEX'], ['clock', 'CLOCK']];


/** The reply of GET /api/midi. Why: the face shows it. */
interface Midi { on: boolean; map: 'cc' | 'hui'; bank: number; in: string; out: string; ins: string[]; outs: string[]; virtual: string | null; scan: string; absent: boolean; table: string; log: string[] }
/** One unit of the Console 1 surface, as GET /api/console1 gives it. */
interface Console1Unit { in: string; out: string; attached: { in: boolean; out: boolean } }
/** The reply of GET /api/console1. Why: the CONSOLE 1 module shows it. */
interface Console1 { strip: Console1Unit; fader: Console1Unit; selected: number | null; ins: string[]; outs: string[]; error: string | null }
/** One analyzer row, as GET /api/midi/analyzer gives it. Why: the strip shows each. */
interface Row { t: number; port: string; dir: 'in' | 'out'; raw: string; type: string; kind: string; channel: number; data: string; did: string }
/** The counts of one port, as the analyzer gives them. Why: the PORT line shows them. */
interface PortStats { port: string; in: number; out: number; per_s: number; last: number; clock: boolean; sense: boolean; stuck: string[] }
/** The reply of GET /api/midi/analyzer. Why: the analyzer face shows it. */
interface Analyzer { now: number; paused: boolean; filter: { port: string; channel: number; type: string[] }; rows: Row[]; next: number; ports: PortStats[]; lamps: number[]; stuck: string[] }

/** The MIDI and MIDI ANALYZER modules. Why: the CONTROL rack mounts them in one element. */
export class MidiView {
  private midiState: Midi | null = null;
  private analyzerState: Analyzer | null = null;
  private console1State: Console1 | null = null;
  private console1Key = '';
  private online: boolean | null = null;
  private since = 0;
  private optionListKey = '';

  /** Keeps the element that the view draws in. Why: build draws in it. */
  constructor(private element: HTMLElement) {}

  /** Draws both modules, connects the keys and starts the polls. Why: the CONTROL rack calls it once. */
  build(): this {
    const selectRow = (id: string, label: string) =>
      `<div class="drawer-row"><label for="${id}">${label}</label><select id="${id}" class="ctrl-select"></select></div>`;
    this.element.innerHTML = `
      <section class="dv-m498 midi-mod" data-rack-break="page" data-rack-group="MIDI" data-rack-units="4" style="--rack-units:4" aria-label="MIDI">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">MIDI</div>
        <div class="midi-card">
          <div class="drawer-section-sub">MIDI IN → CONSOLE → MIDI OUT</div>
          <div class="midi-keys"><button type="button" class="wbs-key dv-key" data-midi="on" aria-pressed="false" title="The MIDI layer in the TAP, and its own ports WBS XTM MIDI">ON</button>
            <span class="midi-state" data-midi-state></span></div>
          ${selectRow('midiIn', 'Input')}${selectRow('midiOut', 'Output')}
          <div class="drawer-row"><label for="midiMap">Map</label><select id="midiMap" class="ctrl-select">
            <option value="cc">WBS CC (channel = channel)</option><option value="hui">Mackie HUI</option></select></div>
          <div class="drawer-row"><label for="midiBank">Bank</label><select id="midiBank" class="ctrl-select"></select></div>
          <pre class="midi-map" data-midi-map></pre>
          <pre class="midi-log" data-midi-log aria-live="polite"></pre>
        </div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>
      <section class="dv-m498 midi-c1" data-rack-group="MIDI" data-rack-units="2" style="--rack-units:2" aria-label="CONSOLE 1">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">CONSOLE 1</div>
        <div class="midi-card">
          ${CONSOLE1_PICKS.map(([id, , , label]) => selectRow(id, label)).join('')}
          <div class="midi-state" data-console1-state aria-live="polite"></div>
        </div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>
      <section class="dv-m498 midi-an" data-rack-group="MIDI" data-rack-units="4" style="--rack-units:4" aria-label="MIDI ANALYZER">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">ANALYZER</div>
        <div class="midi-lamps">${Array.from({ length: 16 }, (_, lampIndex) => `<button type="button" class="midi-lamp" data-midi-ch="${lampIndex + 1}" title="Channel ${lampIndex + 1}: click for it alone"><i class="ir-led ir-led-green"></i><span>${lampIndex + 1}</span></button>`).join('')}</div>
        <div class="drawer-row"><label for="midiAnPort">Port</label><select id="midiAnPort" class="ctrl-select"></select></div>
        <div class="midi-keys">${KINDS.map(([kindKey, label]) => `<button type="button" class="wbs-key dv-key dv-on" data-midi-kind="${kindKey}" aria-pressed="true">${label}</button>`).join('')}</div>
        <div class="midi-keys"><button type="button" class="wbs-key dv-key" data-midi-an="pause" aria-pressed="false">PAUSE</button>
          <button type="button" class="wbs-key dv-key" data-midi-an="clear">CLEAR</button><span class="midi-state" data-midi-port></span></div>
        <div class="midi-stuck" data-midi-stuck></div>
        <div class="snmp-tree midi-strip" data-midi-strip></div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>`;
    for (const id of RINGS) this.ring(id);
    this.element.addEventListener('click', (clickEvent) => this.click(clickEvent));
    this.element.addEventListener('change', (changeEvent) => this.change(changeEvent));
    registerApiHover((hoveredElement) => this.apiOf(hoveredElement));
    new ShownTimer(POLL_MILLISECONDS, () => this.poll()).watch(this.element.querySelector('.midi-mod')!);
    new ShownTimer(POLL_MILLISECONDS, () => this.pollConsole1()).watch(this.element.querySelector('.midi-c1')!);
    new ShownTimer(ANALYZER_POLL_MILLISECONDS, () => this.pollAnalyzer()).watch(this.element.querySelector('.midi-an')!);
    return this;
  }

  /** Turns pick list `id` into a ring: its label the title, the <select> hidden inside. Why: build calls it once. */
  private ring(id: string): void {
    const select = this.query<HTMLSelectElement>(`#${id}`);
    const row = select.closest<HTMLElement>('.drawer-row')!;
    const title = (row.querySelector('label')?.textContent ?? id).toUpperCase();
    row.insertAdjacentHTML('afterend', stepHtml(title, id, title));
    const group = row.nextElementSibling as HTMLElement;
    select.classList.add('dm-hidden-select');
    select.dataset.dmUp = '1';
    group.append(select);
    row.remove();
  }

  /** Gives the states of a ring: each option, its words packed on the screen. Why: paint and the list use it. */
  private optionsOf(group: HTMLElement): StepOption[] {
    const select = group.querySelector('select');
    return select ? Array.from(select.options).map((option) => [option.value, option.text] as StepOption) : [];
  }

  /** Paints every ring from its <select>. Why: the polls fill the selects; the screens follow. */
  private paintRings(): void {
    this.element.querySelectorAll<HTMLElement>('.dm-step').forEach((group) => {
      const select = group.querySelector('select');
      // A list that no reply has filled yet has no state to step to: it keeps its blank screen.
      if (select?.options.length) paintStep(group, this.optionsOf(group), select.value, (value) => ({ 'midi-val': value }));
    });
  }

  /** Gives the element for a selector in this view. Why: each paint step finds its element so. */
  private query<ElementType extends HTMLElement>(selector: string): ElementType { return this.element.querySelector<ElementType>(selector)!; }

  /** Reads GET /api/midi and paints the MIDI module. Why: its timer calls it while the module is shown. */
  private poll(): void {
    fetch(`${DAEMON}/api/midi`, { cache: 'no-store' })
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((reply) => { this.online = true; this.midiState = reply; this.render(); })
      .catch(() => { this.online = false; this.midiState = null; this.render(); });
  }

  /** Posts JSON (JavaScript Object Notation) to the TAP. Gives the reply, or null. Why: each key goes through it. */
  private post(path: string, body: unknown): Promise<any> {
    return fetch(`${DAEMON}${path}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      .then((response) => response.json())
      .catch(() => null);
  }

  /** Sets the MIDI layer and paints its reply. Why: ON and the pick lists call it. */
  private set(body: Partial<Record<'on' | 'map' | 'bank' | 'in' | 'out', unknown>>): void {
    this.post('/api/midi', body).then((reply) => { if (reply?.map) { this.midiState = reply; this.render(); } });
  }

  /** Handles a click on a key: ON, a filter key, a channel lamp, PAUSE or CLEAR. Why: one listener for the view. */
  private click(clickEvent: Event): void {
    const target = clickEvent.target as HTMLElement;
    if (stepScreenClick(clickEvent, (group) => this.optionsOf(group), (_group, value) => ({ 'midi-val': value }))) return;
    const step = target.closest<HTMLElement>('[data-step-dir]');
    const select = step?.closest('.dm-step')?.querySelector('select');
    if (step?.dataset.midiVal !== undefined && select) {
      select.value = step.dataset.midiVal;
      select.dispatchEvent(new Event('change', { bubbles: true }));
      this.paintRings();
      return;
    }
    if (target.closest('[data-midi="on"]') && this.midiState) { this.set({ on: !this.midiState.on }); return; }
    const kind = target.closest<HTMLElement>('[data-midi-kind]');
    if (kind) {
      kind.classList.toggle('dv-on');
      kind.setAttribute('aria-pressed', String(kind.classList.contains('dv-on')));
      this.filter();
      return;
    }
    const channel = target.closest<HTMLElement>('[data-midi-ch]')?.dataset.midiCh;
    if (channel) { this.filter(this.analyzerState?.filter.channel === +channel ? 0 : +channel); return; }
    const action = target.closest<HTMLElement>('[data-midi-an]')?.dataset.midiAn;
    if (action === 'pause') this.post('/api/midi/analyzer', { pause: !this.analyzerState?.paused }).then((reply) => { if (reply) this.paintAnalyzer(reply); });
    else if (action === 'clear') this.post('/api/midi/analyzer', { clear: true }).then(() => { this.since = 0; this.query('[data-midi-strip]').innerHTML = ''; });
  }

  /** Handles a change of a pick list. Why: one listener for the view. */
  private change(changeEvent: Event): void {
    const select = changeEvent.target as HTMLSelectElement;
    if (select.id === 'midiIn') this.set({ in: select.value });
    else if (select.id === 'midiOut') this.set({ out: select.value });
    else if (select.id === 'midiMap') this.set({ map: select.value });
    else if (select.id === 'midiBank') this.set({ bank: +select.value });
    else if (select.id === 'midiAnPort') this.filter();
    const pick = CONSOLE1_PICKS.find(([id]) => id === select.id);
    if (pick) this.post('/api/console1', { unit: pick[1], [pick[2]]: select.value }).then((reply) => { if (reply?.strip) this.paintConsole1(reply); });
  }

  // ── Console 1 ───────────────────────────────────────────────────────────────────────────────────────────────────

  /** Reads GET /api/console1 and paints the CONSOLE 1 module. Why: its timer calls it while the module is shown. */
  private pollConsole1(): void {
    fetch(`${DAEMON}/api/console1`, { cache: 'no-store' })
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((reply: Console1) => this.paintConsole1(reply))
      .catch((reason) => this.paintConsole1(null, reason === 404 ? 'THIS TAP HAS NO CONSOLE 1 SURFACE' : 'NO TAP'));
  }

  /** Paints the four port picks and the state line. Why: the poll and a pick call it. */
  private paintConsole1(reply: Console1 | null, problem = ''): void {
    this.console1State = reply;
    const state = this.query('[data-console1-state]');
    if (!reply) { state.textContent = problem; return; }
    const open = (unit: Console1Unit) => (!unit.in && !unit.out ? 'NO PORT PICKED' : unit.attached.in && unit.attached.out ? 'OPEN' : unit.attached.in ? 'INPUT OPEN' : unit.attached.out ? 'OUTPUT OPEN' : 'NOT PLUGGED IN');
    state.textContent = reply.error ?? `CONSOLE 1: ${open(reply.strip)} · FADER: ${open(reply.fader)}${reply.selected ? ` · CH ${reply.selected}` : ''}`;
    const key = JSON.stringify([reply.ins, reply.outs, reply.strip.in, reply.strip.out, reply.fader.in, reply.fader.out]);
    if (key === this.console1Key) return;
    this.console1Key = key;
    for (const [id, unit, side] of CONSOLE1_PICKS) {
      const names = side === 'in' ? reply.ins : reply.outs;
      this.options(this.query(`#${id}`), [['', 'None'], ...names.map((portName): [string, string] => [portName, portName])], reply[unit][side]);
    }
  }

  /**
   * Sets the analyzer's filter from the keys (all lit: each kind, the rest too), the port pick and `channel`.
   * Why: the filter keys, the port pick and the channel lamps call it.
   */
  private filter(channel = this.analyzerState?.filter.channel ?? 0): void {
    const lit = [...this.element.querySelectorAll<HTMLElement>('[data-midi-kind].dv-on')].map((key) => key.dataset.midiKind!);
    const type = lit.length === KINDS.length ? [] : lit;
    const port = this.query<HTMLSelectElement>('#midiAnPort').value;
    this.post('/api/midi/analyzer', { filter: { port, channel, type } }).then(() => {
      this.since = 0;
      this.query('[data-midi-strip]').innerHTML = '';
      this.pollAnalyzer();
    });
  }

  /**
   * Fills a pick list. A value not in the list is added as "(not plugged in)". The list in use is not changed.
   * Why: the port lists change while the face is open.
   */
  private options(select: HTMLSelectElement, list: [string, string][], now: string): void {
    if (document.activeElement === select) return;
    if (!list.some(([value]) => value === now)) list.push([now, `${now} (not plugged in)`]);
    select.innerHTML = list.map(([value, label]) => `<option value="${escapeMarkup(value)}"${value === now ? ' selected' : ''}>${escapeMarkup(label)}</option>`).join('');
    this.paintRings();
  }

  /** Paints the MIDI module from the last reply. Why: poll and set call it. */
  private render(): void {
    const state = this.query('[data-midi-state]');
    const on = this.query('[data-midi="on"]');
    const midi = this.midiState;
    if (this.online === false || !midi) {
      state.textContent = this.online === false ? 'NO TAP' : '';
      on.classList.remove('dv-on');
      on.setAttribute('aria-pressed', 'false');
      return;
    }
    on.classList.toggle('dv-on', midi.on);
    on.setAttribute('aria-pressed', String(midi.on));
    state.textContent = midi.absent ? 'NO MIDI ON THIS COMPUTER' : midi.on ? (midi.virtual ? `PORTS ${midi.virtual}` : 'ON') : 'OFF';
    state.title = midi.scan;
    const key = JSON.stringify([midi.ins, midi.outs, midi.in, midi.out, midi.map, midi.bank]);
    if (key !== this.optionListKey) {
      this.optionListKey = key;
      this.options(this.query('#midiIn'), [['*', 'Every input'], ['', 'WBS XTM MIDI only'], ...midi.ins.map((portName): [string, string] => [portName, portName])], midi.in);
      this.options(this.query('#midiOut'), [['', 'WBS XTM MIDI only'], ...midi.outs.map((portName): [string, string] => [portName, portName])], midi.out);
      this.query<HTMLSelectElement>('#midiMap').value = midi.map;
      this.paintRings();
      const width = midi.map === 'hui' ? 8 : 16;
      // A bank of eight at a time, up to the console's CHANNELS (128: a CC map is 16 wide, its last bank starts at 113).
      const banks = Array.from({ length: CHANNELS / 8 }, (_, bankIndex) => 1 + 8 * bankIndex);
      this.options(this.query('#midiBank'), banks.filter((bankStart) => bankStart + width - 1 <= CHANNELS).map((bankStart): [string, string] => [String(bankStart), `CH ${bankStart}-${Math.min(CHANNELS, bankStart + width - 1)}`]), String(midi.bank));
    }
    this.query('[data-midi-map]').textContent = midi.table;
    this.query('[data-midi-log]').textContent = midi.log.join('\n');
  }

  // ── The analyzer ────────────────────────────────────────────────────────────────────────────────────────────────

  /** Reads the analyzer rows after `since` and paints them. Why: its timer calls it while the analyzer is shown. */
  private pollAnalyzer(): void {
    fetch(`${DAEMON}/api/midi/analyzer?since=${this.since}`, { cache: 'no-store' })
      .then((response) => (response.ok ? response.json() : Promise.reject(response.status)))
      .then((reply: Analyzer) => this.paintAnalyzer(reply))
      .catch(() => { this.query('[data-midi-port]').textContent = 'NO TAP'; });
  }

  /** Paints the lamps, the keys, the PORT line, the stuck notes and the new rows. Why: each analyzer reply. */
  private paintAnalyzer(reply: Analyzer): void {
    this.analyzerState = reply;
    if (reply.next) this.since = reply.next;
    this.element.querySelectorAll<HTMLElement>('[data-midi-ch]').forEach((lamp, lampIndex) => {
      lamp.querySelector('.ir-led')!.classList.toggle('lit', reply.now - (reply.lamps?.[lampIndex] ?? 0) < LIT_MICROSECONDS);
      lamp.classList.toggle('dv-on', reply.filter.channel === lampIndex + 1);
    });
    const pause = this.query('[data-midi-an="pause"]');
    pause.classList.toggle('dv-on', reply.paused);
    pause.setAttribute('aria-pressed', String(reply.paused));
    const port = this.query<HTMLSelectElement>('#midiAnPort');
    this.options(port, [['', 'Every port'], ...reply.ports.map((portStats): [string, string] => [portStats.port, portStats.port])], reply.filter.port);
    const shown = reply.ports.filter((portStats) => !reply.filter.port || portStats.port === reply.filter.port);
    const rate = shown.reduce((total, portStats) => total + portStats.per_s, 0);
    const marks = [shown.some((portStats) => portStats.clock) && 'CLOCK', shown.some((portStats) => portStats.sense) && 'SENSE'].filter(Boolean).join(' · ');
    this.query('[data-midi-port]').textContent = `${rate}/s${marks ? ` · ${marks}` : ''}${reply.paused ? ' · PAUSED' : ''}`;
    const stuck = this.query('[data-midi-stuck]');
    stuck.textContent = reply.stuck.length ? `STUCK: ${reply.stuck.join(', ')}` : '';
    stuck.classList.toggle('dv-err', reply.stuck.length > 0);
    if (!reply.rows.length) return;
    const strip = this.query('[data-midi-strip]');
    const atEnd = strip.scrollTop + strip.clientHeight > strip.scrollHeight - 30;
    strip.insertAdjacentHTML('beforeend', reply.rows.map((row) => this.row(row)).join(''));
    while (strip.childElementCount > STRIP_ROWS) strip.firstElementChild!.remove();
    if (atEnd) strip.scrollTop = strip.scrollHeight;
  }

  /** Gives one row of the strip as HTML (HyperText Markup Language). Why: paintAnalyzer adds the new rows. */
  private row(row: Row): string {
    const time = new Date(row.t / 1000);
    const clockText = `${time.toLocaleTimeString([], { hour12: false })}.${String(time.getMilliseconds()).padStart(3, '0')}`;
    const channel = row.channel ? `CH ${row.channel}` : '';
    return `<div class="midi-r midi-${row.dir}" title="${escapeMarkup(`${row.port} · ${row.raw}`)}"><span class="midi-t">${clockText}</span><span class="midi-d">${row.dir === 'in' ? 'IN' : 'OUT'}</span>`
      + `<span class="midi-ty">${escapeMarkup(row.type)} ${channel}</span><span class="snmp-v">${escapeMarkup(row.data)}</span><span class="midi-did">${escapeMarkup(row.did)}</span></div>`;
  }

  /** Gives what a control here is on the TAP. Why: the card that a resting pointer opens shows it. */
  private apiOf(target: Element): ApiTarget | null {
    if (!this.element.contains(target)) return null;
    const element = target as HTMLElement, midi = this.midiState;
    const module = 'MIDI';
    const does = 'The MIDI layer in the TAP: MIDI in moves the console, the console goes out as MIDI (WBS CC or Mackie HUI)';
    const analyzerDoes = 'Every MIDI message on every port, in and out, for five minutes, decoded';
    if (element.dataset.midi === 'on') return { module, does, control: 'ON', value: midi?.on ? 'on' : 'off', range: 'true | false', method: 'POST', path: '/api/midi', body: { on: !midi?.on }, read: '/api/midi → on' };
    const selectKeys: Record<string, [string, string]> = { midiIn: ['INPUT', 'in'], midiOut: ['OUTPUT', 'out'], midiMap: ['MAP', 'map'], midiBank: ['BANK', 'bank'] };
    const selected = selectKeys[element.id];
    if (selected && midi) return { module, does, control: selected[0], value: String((midi as any)[selected[1]]), method: 'POST', path: '/api/midi', body: { [selected[1]]: (midi as any)[selected[1]] }, read: `/api/midi → ${selected[1]}` };
    const pick = CONSOLE1_PICKS.find(([id]) => id === element.id);
    const surface = this.console1State;
    if (pick && surface) return { module: 'CONSOLE 1', does: 'The Softube Console 1 surfaces of the TAP: the port of each unit', control: pick[3].toUpperCase(), value: surface[pick[1]][pick[2]], method: 'POST', path: '/api/console1', body: { unit: pick[1], [pick[2]]: surface[pick[1]][pick[2]] }, read: `/api/console1 → ${pick[1]}.${pick[2]}` };
    if (element.dataset.midiAn === 'pause') return { module: 'MIDI ANALYZER', does: analyzerDoes, control: 'PAUSE', value: this.analyzerState?.paused ? 'on' : 'off', range: 'true | false', method: 'POST', path: '/api/midi/analyzer', body: { pause: !this.analyzerState?.paused }, read: '/api/midi/analyzer → paused' };
    if (element.dataset.midiAn === 'clear') return { module: 'MIDI ANALYZER', does: analyzerDoes, control: 'CLEAR', value: '', method: 'POST', path: '/api/midi/analyzer', body: { clear: true } };
    if (element.dataset.midiKind || element.id === 'midiAnPort' || element.dataset.midiCh) {
      return { module: 'MIDI ANALYZER', does: analyzerDoes, control: 'FILTER', value: JSON.stringify(this.analyzerState?.filter ?? {}), range: 'port, channel 0-16, type [note cc pb pc sysex clock other]', method: 'POST', path: '/api/midi/analyzer', body: { filter: this.analyzerState?.filter ?? {} }, read: '/api/midi/analyzer → filter' };
    }
    return null;
  }
}
