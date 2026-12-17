/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * MIDI, a tab of CONTROL: the faces of the TAP's MIDI layer and of the MIDI ANALYZER.
 *
 * Why: the user asked for it (user, 2026-12-12: "this midi stuff now moves to the control modules"; "All of these
 * conversions and hand offs should be there", in the TAP; "all the modules do is control the tap portions that drive
 * it"; "the midi needs an analyzer as well"). The TAP does the work (this repo's rust/: GET / POST /api/midi and
 * /api/midi/analyzer). These two modules only show and set it.
 *
 * - MIDI: ON, INPUT, OUTPUT, MAP (WBS CC | Mackie HUI), BANK; the map and the TAP's last log lines. The TAP's own
 *   ports, "WBS XTM MIDI", are there while it is on.
 * - MIDI ANALYZER: 16 channel lamps (click one: only that channel), PORT, filter keys NOTE CC PB PC SYSEX CLOCK,
 *   PAUSE, CLEAR, the stuck notes, and each message decoded on the paper strip with what the XTM did.
 *
 * The face polls only while it is shown. Used by the XTM's src/views/discovery-view.ts (the MIDI tab of CONTROL).
 */

import { ShownTimer } from '../../src/modules/visible-loop';
import { registerApiHover, type ApiTarget } from '../../src/app/api-hover';
import { tapBase } from '../../src/core/tap-base';
import { CHANNELS } from '../../src/modules/console-size';
import { stepHtml, paintStep, stepScreenClick, type StepOpt } from '../../src/views/xtm/lib/dot-step';

/** The model number on both faces (the words at the foot tell them apart). Why: hold it for the module's board. */
const MODEL = 'M5202';
/** The TAP's address. Why: the face reads and sets the TAP's MIDI layer. */
const DAEMON = tapBase();
/** The poll period of the MIDI module (ms). Why: the settings and the port lists change slowly. */
const POLL_MS = 1000;
/** The poll period of the analyzer (ms). Why: the strip and the lamps must follow the traffic. */
const AN_MS = 250;
/** The rows kept on the strip (the TAP keeps five minutes). Why: the page must stay small. */
const STRIP_ROWS = 400;
/** A channel lamp stays lit this long after its last message (µs). Why: one short message must show. */
const LIT_US = 300_000;
/** The pick lists that are rings: a red two-row screen with BACK / NEXT (the setting-rings rule; user, 2026-12-13:
 * "SCALE RULE!": the faces as large as the module, as the SETTINGS modules). Their <select> stays, hidden. */
const RINGS = ['midiIn', 'midiOut', 'midiMap', 'midiBank', 'midiAnPort'];

/** The analyzer's filter keys: (key, label). Why: build makes one key for each. */
const KINDS: [string, string][] = [['note', 'NOTE'], ['cc', 'CC'], ['pb', 'PB'], ['pc', 'PC'], ['sysex', 'SYSEX'], ['clock', 'CLOCK']];

/** Escapes text for HTML. Why: port names and decoded data go into the page. */
const esc = (v: unknown) =>
  String(v ?? '').replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]!));

/** The reply of GET /api/midi. Why: the face shows it. */
interface Midi { on: boolean; map: 'cc' | 'hui'; bank: number; in: string; out: string; ins: string[]; outs: string[]; virtual: string | null; scan: string; absent: boolean; table: string; log: string[] }
/** One analyzer row, as GET /api/midi/analyzer gives it. Why: the strip shows each. */
interface Row { t: number; port: string; dir: 'in' | 'out'; raw: string; type: string; kind: string; channel: number; data: string; did: string }
/** The counts of one port, as the analyzer gives them. Why: the PORT line shows them. */
interface PortStats { port: string; in: number; out: number; per_s: number; last: number; clock: boolean; sense: boolean; stuck: string[] }
/** The reply of GET /api/midi/analyzer. Why: the analyzer face shows it. */
interface Analyzer { now: number; paused: boolean; filter: { port: string; channel: number; type: string[] }; rows: Row[]; next: number; ports: PortStats[]; lamps: number[]; stuck: string[] }

/** The MIDI and MIDI ANALYZER modules. Why: the CONTROL rack mounts them in one element. */
export class MidiView {
  private d: Midi | null = null;
  private a: Analyzer | null = null;
  private online: boolean | null = null;
  private since = 0;
  private optKey = '';

  /** Keeps the element that the view draws in. Why: build draws in it. */
  constructor(private el: HTMLElement) {}

  /** Draws both modules, connects the keys and starts the polls. Why: the CONTROL rack calls it once. */
  build(): this {
    const sel = (id: string, label: string) =>
      `<div class="drawer-row"><label for="${id}">${label}</label><select id="${id}" class="ctrl-select"></select></div>`;
    this.el.innerHTML = `
      <section class="dv-m498 midi-mod" data-rack-break="page" data-rack-group="MIDI" data-rack-units="4" style="--rack-units:4" aria-label="MIDI">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">MIDI</div>
        <div class="midi-card">
          <div class="drawer-section-sub">MIDI IN → CONSOLE → MIDI OUT</div>
          <div class="midi-keys"><button type="button" class="dv-key" data-midi="on" aria-pressed="false" title="The MIDI layer in the TAP, and its own ports WBS XTM MIDI">ON</button>
            <span class="midi-state" data-midi-state></span></div>
          ${sel('midiIn', 'Input')}${sel('midiOut', 'Output')}
          <div class="drawer-row"><label for="midiMap">Map</label><select id="midiMap" class="ctrl-select">
            <option value="cc">WBS CC (channel = channel)</option><option value="hui">Mackie HUI</option></select></div>
          <div class="drawer-row"><label for="midiBank">Bank</label><select id="midiBank" class="ctrl-select"></select></div>
          <pre class="midi-map" data-midi-map></pre>
          <pre class="midi-log" data-midi-log aria-live="polite"></pre>
        </div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>
      <section class="dv-m498 midi-an" data-rack-group="MIDI" data-rack-units="4" style="--rack-units:4" aria-label="MIDI ANALYZER">
        <div class="dv-m498-top"><span>WBS</span><i class="dv-screw"></i><span>${MODEL}</span></div><div class="wbs-mod-does">ANALYZER</div>
        <div class="midi-lamps">${Array.from({ length: 16 }, (_, i) => `<button type="button" class="midi-lamp" data-midi-ch="${i + 1}" title="Channel ${i + 1}: click for it alone"><i class="ir-led ir-led-green"></i><span>${i + 1}</span></button>`).join('')}</div>
        <div class="drawer-row"><label for="midiAnPort">Port</label><select id="midiAnPort" class="ctrl-select"></select></div>
        <div class="midi-keys">${KINDS.map(([k, l]) => `<button type="button" class="dv-key dv-on" data-midi-kind="${k}" aria-pressed="true">${l}</button>`).join('')}</div>
        <div class="midi-keys"><button type="button" class="dv-key" data-midi-an="pause" aria-pressed="false">PAUSE</button>
          <button type="button" class="dv-key" data-midi-an="clear">CLEAR</button><span class="midi-state" data-midi-port></span></div>
        <div class="midi-stuck" data-midi-stuck></div>
        <div class="snmp-tree midi-strip" data-midi-strip></div>
        <i class="dv-screw dv-screw-bottom"></i>
      </section>`;
    for (const id of RINGS) this.ring(id);
    this.el.addEventListener('click', (e) => this.click(e));
    this.el.addEventListener('change', (e) => this.change(e));
    registerApiHover((el) => this.apiOf(el));
    new ShownTimer(POLL_MS, () => this.poll()).watch(this.el.querySelector('.midi-mod')!);
    new ShownTimer(AN_MS, () => this.pollAnalyzer()).watch(this.el.querySelector('.midi-an')!);
    return this;
  }

  /** Turns pick list `id` into a ring: its label the title, the <select> hidden inside. Why: build calls it once. */
  private ring(id: string): void {
    const sel = this.q<HTMLSelectElement>(`#${id}`);
    const row = sel.closest<HTMLElement>('.drawer-row')!;
    const title = (row.querySelector('label')?.textContent ?? id).toUpperCase();
    row.insertAdjacentHTML('afterend', stepHtml(title, id, title));
    const grp = row.nextElementSibling as HTMLElement;
    sel.classList.add('dm-hidden-select');
    sel.dataset.dmUp = '1';
    grp.append(sel);
    row.remove();
  }

  /** Gives the states of a ring: each option, its words packed on the screen. Why: paint and the list use it. */
  private optsOf(grp: HTMLElement): StepOpt[] {
    const sel = grp.querySelector('select');
    return sel ? Array.from(sel.options).map((o) => [o.value, o.text] as StepOpt) : [];
  }

  /** Paints every ring from its <select>. Why: the polls fill the selects; the screens follow. */
  private paintRings(): void {
    this.el.querySelectorAll<HTMLElement>('.dm-step').forEach((g) => {
      const sel = g.querySelector('select');
      if (sel) paintStep(g, this.optsOf(g), sel.value, (v) => ({ 'midi-val': v }));
    });
  }

  /** Gives the element for a selector in this view. Why: each paint step finds its element so. */
  private q<T extends HTMLElement>(s: string): T { return this.el.querySelector<T>(s)!; }

  /** Reads GET /api/midi and paints the MIDI module. Why: its timer calls it while the module is shown. */
  private poll(): void {
    fetch(`${DAEMON}/api/midi`, { cache: 'no-store' })
      .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
      .then((d) => { this.online = true; this.d = d; this.render(); })
      .catch(() => { this.online = false; this.d = null; this.render(); });
  }

  /** Posts JSON to the TAP. Gives the reply, or null. Why: each key goes through it. */
  private post(path: string, body: unknown): Promise<any> {
    return fetch(`${DAEMON}${path}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(body) })
      .then((r) => r.json())
      .catch(() => null);
  }

  /** Sets the MIDI layer and paints its reply. Why: ON and the pick lists call it. */
  private set(body: Partial<Record<'on' | 'map' | 'bank' | 'in' | 'out', unknown>>): void {
    this.post('/api/midi', body).then((d) => { if (d?.map) { this.d = d; this.render(); } });
  }

  /** Handles a click on a key: ON, a filter key, a channel lamp, PAUSE or CLEAR. Why: one listener for the view. */
  private click(e: Event): void {
    const t = e.target as HTMLElement;
    if (stepScreenClick(e, (g) => this.optsOf(g), (_g, v) => ({ 'midi-val': v }))) return;
    const step = t.closest<HTMLElement>('[data-step-dir]');
    const sel = step?.closest('.dm-step')?.querySelector('select');
    if (step?.dataset.midiVal !== undefined && sel) {
      sel.value = step.dataset.midiVal;
      sel.dispatchEvent(new Event('change', { bubbles: true }));
      this.paintRings();
      return;
    }
    if (t.closest('[data-midi="on"]') && this.d) { this.set({ on: !this.d.on }); return; }
    const kind = t.closest<HTMLElement>('[data-midi-kind]');
    if (kind) {
      kind.classList.toggle('dv-on');
      kind.setAttribute('aria-pressed', String(kind.classList.contains('dv-on')));
      this.filter();
      return;
    }
    const ch = t.closest<HTMLElement>('[data-midi-ch]')?.dataset.midiCh;
    if (ch) { this.filter(this.a?.filter.channel === +ch ? 0 : +ch); return; }
    const act = t.closest<HTMLElement>('[data-midi-an]')?.dataset.midiAn;
    if (act === 'pause') this.post('/api/midi/analyzer', { pause: !this.a?.paused }).then((a) => { if (a) this.paintAnalyzer(a); });
    else if (act === 'clear') this.post('/api/midi/analyzer', { clear: true }).then(() => { this.since = 0; this.q('[data-midi-strip]').innerHTML = ''; });
  }

  /** Handles a change of a pick list. Why: one listener for the view. */
  private change(e: Event): void {
    const s = e.target as HTMLSelectElement;
    if (s.id === 'midiIn') this.set({ in: s.value });
    else if (s.id === 'midiOut') this.set({ out: s.value });
    else if (s.id === 'midiMap') this.set({ map: s.value });
    else if (s.id === 'midiBank') this.set({ bank: +s.value });
    else if (s.id === 'midiAnPort') this.filter();
  }

  /**
   * Sets the analyzer's filter from the keys (all lit: each kind, the rest too), the port pick and `channel`.
   * Why: the filter keys, the port pick and the channel lamps call it.
   */
  private filter(channel = this.a?.filter.channel ?? 0): void {
    const lit = [...this.el.querySelectorAll<HTMLElement>('[data-midi-kind].dv-on')].map((k) => k.dataset.midiKind!);
    const type = lit.length === KINDS.length ? [] : lit;
    const port = this.q<HTMLSelectElement>('#midiAnPort').value;
    this.post('/api/midi/analyzer', { filter: { port, channel, type } }).then(() => {
      this.since = 0;
      this.q('[data-midi-strip]').innerHTML = '';
      this.pollAnalyzer();
    });
  }

  /**
   * Fills a pick list. A value not in the list is added as "(not plugged in)". The list in use is not changed.
   * Why: the port lists change while the face is open.
   */
  private options(sel: HTMLSelectElement, list: [string, string][], now: string): void {
    if (document.activeElement === sel) return;
    if (!list.some(([v]) => v === now)) list.push([now, `${now} (not plugged in)`]);
    sel.innerHTML = list.map(([v, l]) => `<option value="${esc(v)}"${v === now ? ' selected' : ''}>${esc(l)}</option>`).join('');
    this.paintRings();
  }

  /** Paints the MIDI module from the last reply. Why: poll and set call it. */
  private render(): void {
    const state = this.q('[data-midi-state]');
    const on = this.q('[data-midi="on"]');
    const d = this.d;
    if (this.online === false || !d) {
      state.textContent = this.online === false ? 'NO TAP' : '';
      on.classList.remove('dv-on');
      return;
    }
    on.classList.toggle('dv-on', d.on);
    on.setAttribute('aria-pressed', String(d.on));
    state.textContent = d.absent ? 'NO MIDI ON THIS COMPUTER' : d.on ? (d.virtual ? `PORTS ${d.virtual}` : 'ON') : 'OFF';
    state.title = d.scan;
    const key = JSON.stringify([d.ins, d.outs, d.in, d.out, d.map, d.bank]);
    if (key !== this.optKey) {
      this.optKey = key;
      this.options(this.q('#midiIn'), [['*', 'Every input'], ['', 'WBS XTM MIDI only'], ...d.ins.map((n): [string, string] => [n, n])], d.in);
      this.options(this.q('#midiOut'), [['', 'WBS XTM MIDI only'], ...d.outs.map((n): [string, string] => [n, n])], d.out);
      this.q<HTMLSelectElement>('#midiMap').value = d.map;
      this.paintRings();
      const width = d.map === 'hui' ? 8 : 16;
      // A bank of eight at a time, up to the console's CHANNELS (128: a CC map is 16 wide, its last bank starts at 113).
      const banks = Array.from({ length: CHANNELS / 8 }, (_, i) => 1 + 8 * i);
      this.options(this.q('#midiBank'), banks.filter((b) => b + width - 1 <= CHANNELS).map((b): [string, string] => [String(b), `CH ${b}-${Math.min(CHANNELS, b + width - 1)}`]), String(d.bank));
    }
    this.q('[data-midi-map]').textContent = d.table;
    this.q('[data-midi-log]').textContent = d.log.join('\n');
  }

  // ── The analyzer ────────────────────────────────────────────────────────────────────────────────────────────────

  /** Reads the analyzer rows after `since` and paints them. Why: its timer calls it while the analyzer is shown. */
  private pollAnalyzer(): void {
    fetch(`${DAEMON}/api/midi/analyzer?since=${this.since}`, { cache: 'no-store' })
      .then((r) => (r.ok ? r.json() : Promise.reject(r.status)))
      .then((a: Analyzer) => this.paintAnalyzer(a))
      .catch(() => { this.q('[data-midi-port]').textContent = 'NO TAP'; });
  }

  /** Paints the lamps, the keys, the PORT line, the stuck notes and the new rows. Why: each analyzer reply. */
  private paintAnalyzer(a: Analyzer): void {
    this.a = a;
    if (a.next) this.since = a.next;
    this.el.querySelectorAll<HTMLElement>('[data-midi-ch]').forEach((b, i) => {
      b.querySelector('.ir-led')!.classList.toggle('lit', a.now - (a.lamps?.[i] ?? 0) < LIT_US);
      b.classList.toggle('dv-on', a.filter.channel === i + 1);
    });
    const pause = this.q('[data-midi-an="pause"]');
    pause.classList.toggle('dv-on', a.paused);
    pause.setAttribute('aria-pressed', String(a.paused));
    const port = this.q<HTMLSelectElement>('#midiAnPort');
    this.options(port, [['', 'Every port'], ...a.ports.map((p): [string, string] => [p.port, p.port])], a.filter.port);
    const shown = a.ports.filter((p) => !a.filter.port || p.port === a.filter.port);
    const rate = shown.reduce((s, p) => s + p.per_s, 0);
    const marks = [shown.some((p) => p.clock) && 'CLOCK', shown.some((p) => p.sense) && 'SENSE'].filter(Boolean).join(' · ');
    this.q('[data-midi-port]').textContent = `${rate}/s${marks ? ` · ${marks}` : ''}${a.paused ? ' · PAUSED' : ''}`;
    const stuck = this.q('[data-midi-stuck]');
    stuck.textContent = a.stuck.length ? `STUCK: ${a.stuck.join(', ')}` : '';
    stuck.classList.toggle('dv-err', a.stuck.length > 0);
    if (!a.rows.length) return;
    const strip = this.q('[data-midi-strip]');
    const atEnd = strip.scrollTop + strip.clientHeight > strip.scrollHeight - 30;
    strip.insertAdjacentHTML('beforeend', a.rows.map((r) => this.row(r)).join(''));
    while (strip.childElementCount > STRIP_ROWS) strip.firstElementChild!.remove();
    if (atEnd) strip.scrollTop = strip.scrollHeight;
  }

  /** Gives one row of the strip as HTML. Why: paintAnalyzer adds the new rows. */
  private row(r: Row): string {
    const t = new Date(r.t / 1000);
    const hms = `${t.toLocaleTimeString([], { hour12: false })}.${String(t.getMilliseconds()).padStart(3, '0')}`;
    const ch = r.channel ? `CH ${r.channel}` : '';
    return `<div class="midi-r midi-${r.dir}" title="${esc(`${r.port} · ${r.raw}`)}"><span class="midi-t">${hms}</span><span class="midi-d">${r.dir === 'in' ? 'IN' : 'OUT'}</span>`
      + `<span class="midi-ty">${esc(r.type)} ${ch}</span><span class="snmp-v">${esc(r.data)}</span><span class="midi-did">${esc(r.did)}</span></div>`;
  }

  /** Gives what a control here is on the TAP. Why: the card that a resting pointer opens shows it. */
  private apiOf(el: Element): ApiTarget | null {
    if (!this.el.contains(el)) return null;
    const h = el as HTMLElement, d = this.d;
    const module = 'MIDI';
    const does = 'The MIDI layer in the TAP: MIDI in moves the console, the console goes out as MIDI (WBS CC or Mackie HUI)';
    const an = 'Every MIDI message on every port, in and out, for five minutes, decoded';
    if (h.dataset.midi === 'on') return { module, does, control: 'ON', value: d?.on ? 'on' : 'off', range: 'true | false', method: 'POST', path: '/api/midi', body: { on: !d?.on }, read: '/api/midi → on' };
    const sel: Record<string, [string, string]> = { midiIn: ['INPUT', 'in'], midiOut: ['OUTPUT', 'out'], midiMap: ['MAP', 'map'], midiBank: ['BANK', 'bank'] };
    const s = sel[h.id];
    if (s && d) return { module, does, control: s[0], value: String((d as any)[s[1]]), method: 'POST', path: '/api/midi', body: { [s[1]]: (d as any)[s[1]] }, read: `/api/midi → ${s[1]}` };
    if (h.dataset.midiAn === 'pause') return { module: 'MIDI ANALYZER', does: an, control: 'PAUSE', value: this.a?.paused ? 'on' : 'off', range: 'true | false', method: 'POST', path: '/api/midi/analyzer', body: { pause: !this.a?.paused }, read: '/api/midi/analyzer → paused' };
    if (h.dataset.midiAn === 'clear') return { module: 'MIDI ANALYZER', does: an, control: 'CLEAR', value: '', method: 'POST', path: '/api/midi/analyzer', body: { clear: true } };
    if (h.dataset.midiKind || h.id === 'midiAnPort' || h.dataset.midiCh) {
      return { module: 'MIDI ANALYZER', does: an, control: 'FILTER', value: JSON.stringify(this.a?.filter ?? {}), range: 'port, channel 0-16, type [note cc pb pc sysex clock other]', method: 'POST', path: '/api/midi/analyzer', body: { filter: this.a?.filter ?? {} }, read: '/api/midi/analyzer → filter' };
    }
    return null;
  }
}
