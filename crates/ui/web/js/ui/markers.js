// Marqueurs de tempo et de mesure : une bande au-dessus de la règle montre chaque endroit où le tempo ou le chiffrage change
// (« ♩ = 90 · 3/4 »). Un clic ouvre le marqueur (modifier, supprimer) ; « ＋ marqueur » en pose un à la mesure de la tête de lecture.

import { buildMarkers, markerLabel, sampleToX } from "../time.js";
import { field, number } from "./time-menu.js";
import { menuEl, showMenu, closeMenu } from "./track-menu.js";

export class Markers {
  constructor(el, state, client, timeline) {
    this.el = el;
    this.state = state;
    this.client = client;
    this.timeline = timeline;
    this.key = "";
    document.getElementById("btn-add-marker")?.addEventListener("click", (e) => this.open(null, e.currentTarget));
    document.getElementById("btn-locator")?.addEventListener("click", () => this.addLocator());
    // Les repères (marqueurs nommés) arrivent avec les accords et la structure.
    client.on("chords", (e) => {
      state.markers = e.markers ?? [];
      this.key = "";
      this.refresh();
    });
  }

  /** Pose un repère à la position de lecture (même pendant une prise) ; l'hôte le nomme « Marqueur N ». */
  addLocator() {
    this.client.send({ type: "add_marker" });
  }

  /** Menu d'un repère : aller là, renommer, couleur, supprimer. */
  #openLocator(m, anchor) {
    const { client } = this;
    const menu = menuEl();
    menu.classList.add("time-form");
    const h = document.createElement("div");
    h.className = "heading";
    h.textContent = "Repère";
    const name = document.createElement("input");
    name.type = "text";
    name.value = m.name;
    name.maxLength = 60;
    name.setAttribute("aria-label", "Nom du repère");
    const color = document.createElement("input");
    color.type = "color";
    color.value = m.color ?? "#e0a030";
    color.setAttribute("aria-label", "Couleur du repère");
    const apply = () => {
      const patch = {};
      if (name.value.trim() && name.value.trim() !== m.name) patch.name = name.value.trim();
      if (color.value !== (m.color ?? "#e0a030")) patch.color = color.value;
      closeMenu();
      if (Object.keys(patch).length) client.send({ type: "edit_marker", id: m.id, ...patch });
    };
    const ok = document.createElement("button");
    ok.type = "button";
    ok.className = "item tm-ok";
    ok.textContent = "Appliquer";
    ok.addEventListener("click", apply);
    menu.addEventListener("keydown", (e) => e.key === "Enter" && apply());
    const go = document.createElement("button");
    go.type = "button";
    go.className = "item";
    go.textContent = "Aller à ce repère";
    go.addEventListener("click", () => {
      closeMenu();
      client.send({ type: "seek", pos: Math.round(this.state.tempo.samplesAt(m.at[0] / m.at[1])) });
    });
    const del = document.createElement("button");
    del.type = "button";
    del.className = "item tm-del";
    del.textContent = "Supprimer le repère";
    del.addEventListener("click", () => {
      closeMenu();
      client.send({ type: "delete_markers", ids: [m.id] });
    });
    menu.append(h, field("Nom", name), field("Couleur", color), ok, go, del);
    showMenu(menu, anchor);
    name.select();
  }

  /** Repositionne les marqueurs ; ne reconstruit que si la vue ou le projet ont changé. */
  refresh() {
    const { project, view } = this.state;
    if (!project) return;
    const key = `${view.start}|${view.spp}|${this.timeline.width}|${JSON.stringify(project.tempo_map)}|${JSON.stringify(project.meters)}|${JSON.stringify(this.state.markers ?? [])}`;
    if (key === this.key) return;
    this.key = key;
    this.el.replaceChildren();
    for (const m of buildMarkers(project)) {
      const x = sampleToX(view, m.sample);
      if (x < -200 || x > this.timeline.width + 20) continue;
      const b = document.createElement("button");
      b.type = "button";
      b.className = "marker";
      b.style.left = `${Math.max(0, x)}px`;
      b.textContent = markerLabel(m);
      b.title = `Mesure ${m.bar}${m.midBar ? " (en cours de mesure)" : ""} — cliquer pour modifier ou supprimer`;
      b.addEventListener("click", () => this.open(m, b));
      this.el.append(b);
    }
    // Repères nommés : un petit drapeau à la couleur du repère, avec son nom.
    for (const m of this.state.markers ?? []) {
      const x = sampleToX(view, this.state.tempo.samplesAt(m.at[0] / m.at[1]));
      if (x < -200 || x > this.timeline.width + 20) continue;
      const b = document.createElement("button");
      b.type = "button";
      b.className = "marker locator";
      b.style.left = `${Math.max(0, x)}px`;
      if (m.color) b.style.setProperty("--lc", m.color);
      b.textContent = `⚑ ${m.name}`;
      b.title = `${m.name} — cliquer pour renommer, aller là ou supprimer`;
      b.addEventListener("click", () => this.#openLocator(m, b));
      this.el.append(b);
    }
  }

  /** Formulaire : `marker` = un marqueur existant, `null` = en créer un à la mesure de la tête de lecture. */
  open(marker, anchor) {
    const { state, client } = this;
    const { tempo, meters_: meters, project } = state;
    const bar0 = marker ? marker.bar - 1 : Math.max(0, meters.locate(Math.max(0, tempo.wholeAt(state.pos))).bar);
    const sample = tempo.samplesAt(meters.barStart(bar0));
    const curBpm = Math.round((marker?.tempo?.bpm ?? tempo.bpmAt(sample)) * 100) / 100;
    const curMeter = marker?.meter ?? meters.meterAtBar(bar0);

    const m = menuEl();
    m.classList.add("time-form");
    const h = document.createElement("div");
    h.className = "heading";
    h.textContent = marker ? `Marqueur — mesure ${marker.bar}` : "Nouveau marqueur";
    const bar = number(bar0 + 1, { min: 1, max: 9999 });
    bar.disabled = !!marker;
    const bpm = number(curBpm, { min: 20, max: 400, step: 0.1 });
    const num = number(curMeter.num, { min: 1, max: 32 });
    const den = document.createElement("select");
    for (const d of [1, 2, 4, 8, 16, 32]) {
      const o = document.createElement("option");
      o.value = String(d);
      o.textContent = `1/${d}`;
      o.selected = d === curMeter.den;
      den.append(o);
    }
    // Changement en milieu de mesure : « au temps » ≥ 2 raccourcit la mesure choisie, le nouveau chiffrage commence à la suivante.
    const beat = number(1, { min: 1, max: 64 });
    beat.disabled = !!marker;
    const beatRow = field("Au temps (1 = début de mesure)", beat);
    beatRow.title = "Pour changer de chiffrage au milieu d'une mesure : la mesure est raccourcie à ses temps d'avant et le nouveau chiffrage commence à la mesure suivante";
    m.append(h, field("Mesure", bar), field("Noires par minute", bpm), field("Temps par mesure", num), field("Valeur du temps", den));
    if (!marker) m.append(beatRow);
    // Tempo progressif : seulement pour un tempo déjà posé (un palier suivant doit exister pour que le tempo glisse jusqu'à lui).
    const hasNext = !!marker?.tempo && (project.tempo_map ?? []).some((t) => t.pos[0] * marker.tempo.pos[1] > marker.tempo.pos[0] * t.pos[1]);
    const ramp = document.createElement("input");
    ramp.type = "checkbox";
    ramp.checked = !!marker?.tempo?.ramp;
    ramp.disabled = !hasNext;
    const rampRow = field("Glisse vers le tempo suivant", ramp);
    rampRow.title = hasNext ? "Accélérando ou ralentendo : le tempo change progressivement jusqu'au marqueur de tempo suivant" : "Il faut un autre changement de tempo plus loin pour que le tempo puisse glisser jusqu'à lui";
    if (marker?.tempo) m.append(rampRow);

    const apply = () => {
      const at = Number(bar.value);
      const b0 = at - 1;
      const t = tempo.bpmAt(tempo.samplesAt(meters.barStart(b0)));
      const mt = meters.meterAtBar(b0);
      const hasTempo = !!marker?.tempo;
      const hasMeter = !!marker?.meter;
      closeMenu();
      if (Number(bpm.value) !== (hasTempo ? marker.tempo.bpm : Math.round(t * 100) / 100)) client.send({ type: "set_tempo", bpm: Number(bpm.value), at_bar: at });
      if (hasTempo && ramp.checked !== !!marker.tempo.ramp && !ramp.disabled) client.send({ type: "set_tempo_ramp", pos: marker.tempo.pos, on: ramp.checked });
      if (Number(num.value) !== (hasMeter ? marker.meter.num : mt.num) || Number(den.value) !== (hasMeter ? marker.meter.den : mt.den)) {
        client.send({ type: "set_meter", num: Number(num.value), den: Number(den.value), at_bar: at, ...(!marker && Number(beat.value) >= 2 ? { at_beat: Number(beat.value) } : {}) });
      }
    };
    const ok = document.createElement("button");
    ok.type = "button";
    ok.className = "item tm-ok";
    ok.textContent = "Appliquer";
    ok.addEventListener("click", apply);
    m.addEventListener("keydown", (e) => e.key === "Enter" && apply());
    m.append(ok);

    if (marker) {
      const first = marker.bar === 1 && !marker.midBar;
      const del = document.createElement("button");
      del.type = "button";
      del.className = "item tm-del";
      del.textContent = "Supprimer le marqueur";
      del.disabled = first;
      del.title = first ? "Le tempo et le chiffrage du début ne se suppriment pas" : "";
      del.addEventListener("click", () => {
        closeMenu();
        if (marker.tempo && marker.tempo.pos[0] !== 0) client.send({ type: "remove_tempo", pos: marker.tempo.pos });
        if (marker.meter && marker.bar >= 2) client.send({ type: "remove_meter", at_bar: marker.bar });
      });
      m.append(del);
    }
    showMenu(m, anchor);
  }
}
