import test from "node:test";
import assert from "node:assert/strict";
import { rangeFor, valueToFrac, fracToValue, toPos, insertPoint, movePoint, removePoint, toggleCurve, valueAtWhole, targetKey, sameTarget, targetLabel, valueText } from "../js/automation-model.js";

const P = (n, d, value, curve = "linear") => ({ pos: [n, d], value, curve });

test("plages : dB pour le gain et les envois, linéaire pour le pan et les plugins", () => {
  const db = rangeFor({ kind: "gain" });
  assert.equal(valueToFrac(db, 1), 60 / 66); // 0 dB
  assert.equal(valueToFrac(db, 0), 0);
  assert.ok(Math.abs(fracToValue(db, 60 / 66) - 1) < 1e-9);
  assert.equal(fracToValue(db, 0), 0, "le bas de la plage coupe");
  assert.equal(valueToFrac(rangeFor({ kind: "pan" }), 0), 0.5);
  assert.equal(fracToValue(rangeFor({ kind: "pan" }), 1), 1);
  const plug = rangeFor({ kind: "insert", insert: 3, param: 4 }, { min: 20, max: 20000, default: 1000 });
  assert.equal(fracToValue(plug, 0.5), 10010);
  assert.equal(valueToFrac(plug, 20000), 1);
});

test("positions : grille fine de 1/3 840 de ronde", () => {
  assert.deepEqual(toPos(0.25), [1, 4]);
  assert.deepEqual(toPos(1 / 3), [1280, 3840].map((x, i) => (i ? 3 : 1)).slice(0, 2).length === 2 ? [1, 3] : [1, 3]);
  assert.deepEqual(toPos(-5), [0, 1]);
});

test("édition de points : insérer, déplacer entre les voisins, supprimer, palier", () => {
  let pts = [P(0, 1, 0.5), P(1, 1, 1.0)];
  const ins = insertPoint(pts, [1, 2], 0.2);
  assert.deepEqual(ins.points.map((p) => p.value), [0.5, 0.2, 1.0]);
  assert.equal(ins.index, 1);
  // Même position : remplace.
  assert.equal(insertPoint(ins.points, [1, 2], 0.9).points.length, 3);
  // Déplacer au-delà du voisin : bloqué à un tick près ; en dessous de zéro : 0.
  const moved = movePoint(ins.points, 1, [5, 1], 0.3);
  assert.deepEqual(moved.points[1].pos, [3839, 3840]);
  assert.equal(moved.points[1].value, 0.3);
  assert.deepEqual(movePoint(ins.points, 0, [0, 1], 0.7).points[0].pos, [0, 1]);
  assert.deepEqual(movePoint(ins.points, 2, [1, 2], 0.7).points[2].pos, [1921, 3840], "ne peut pas atteindre le voisin");
  assert.equal(removePoint(ins.points, 1).length, 2);
  assert.equal(toggleCurve(pts, 0)[0].curve, "smooth");
  let q = pts;
  const seen = [];
  for (let k = 0; k < 5; k++) { q = toggleCurve(q, 0); seen.push(q[0].curve); }
  assert.deepEqual(seen, ["smooth", "slow", "fast", "step", "linear"], "cinq formes, puis retour à la ligne");
  assert.equal(toggleCurve(pts, 0, "step")[0].curve, "step");
});

test("valeur de la courbe : avant, entre (linéaire et palier), après", () => {
  const pts = [P(0, 1, 0), P(1, 1, 1, "step"), P(2, 1, 0.5)];
  assert.equal(valueAtWhole(pts, -1), 0);
  assert.equal(valueAtWhole(pts, 0.5), 0.5);
  assert.equal(valueAtWhole(pts, 1.5), 1, "palier : garde la valeur du point");
  assert.equal(valueAtWhole(pts, 5), 0.5);
  assert.equal(valueAtWhole([], 1), null);
});

test("cibles : clés, libellés, textes de valeur", () => {
  assert.equal(targetKey({ kind: "send", to: 2 }), "send:2");
  assert.ok(sameTarget({ kind: "insert", insert: 1, param: 3 }, { kind: "insert", insert: 1, param: 3 }));
  assert.ok(!sameTarget({ kind: "gain" }, { kind: "pan" }));
  const project = { nodes: [{ id: 0, kind: "master", name: "Sortie" }, { id: 2, kind: "bus", name: "Réverbe" }] };
  const node = { inserts: [{ id: 7, name: "Compresseur" }] };
  assert.equal(targetLabel(node, project, { kind: "send", to: 2 }), "Envoi → Réverbe");
  assert.equal(targetLabel(node, project, { kind: "send", to: 0 }), "Envoi → Sortie");
  assert.equal(targetLabel(node, project, { kind: "insert", insert: 7, param: 0 }, "Seuil"), "Compresseur : Seuil");
  assert.equal(valueText(rangeFor({ kind: "gain" }), 1), "+0.0 dB");
  assert.equal(valueText(rangeFor({ kind: "gain" }), 0), "-∞ dB");
  assert.equal(valueText(rangeFor({ kind: "pan" }), -0.5), "50 G");
});

test("valeurs affichées : en lecture la courbe commande (le fader suit), en trim, désactivée ou sans courbe c'est le réglage manuel", async () => {
  const { shownValues } = await import("../js/automation-model.js");
  const lane = (kind, mode, v0, v1, extra = {}) => ({ target: { kind, ...extra }, mode, points: [{ pos: [0, 1], value: v0, curve: "linear" }, { pos: [1, 1], value: v1, curve: "linear" }] });
  const node = { gain: 0.9, pan: 0.2, automation: [lane("gain", "read", 0, 1), lane("pan", "trim", -1, 1), lane("send", "read", 0.5, 1.5, { to: 3 })] };
  const s = shownValues(node, 0.5);
  assert.equal(s.gain, 0.5);
  assert.ok(s.gainAuto);
  assert.equal(s.pan, 0.2, "trim : le fader garde sa valeur");
  assert.ok(!s.panAuto);
  assert.equal(s.send(3, 0.7), 1);
  assert.equal(s.send(9, 0.7), 0.7, "pas de courbe sur cet envoi");
  assert.ok(s.sendAuto(3) && !s.sendAuto(9));
  const off = shownValues({ gain: 0.9, pan: 0, automation: [lane("gain", "off", 0, 1)] }, 0.5);
  assert.equal(off.gain, 0.9);
  assert.equal(shownValues({ gain: 0.4, pan: 0 }, 1).gain, 0.4, "sans automation");
});

import { curveShape } from "../js/automation-model.js";

test("formes de courbe : mêmes formules que le moteur, 0 → 0 et 1 → 1, croissantes", () => {
  for (const c of ["linear", "smooth", "slow", "fast"]) {
    assert.equal(curveShape(c, 0), 0);
    assert.equal(curveShape(c, 1), 1);
    let prev = -1;
    for (let k = 0; k <= 20; k++) { const v = curveShape(c, k / 20); assert.ok(v >= prev, c); prev = v; }
  }
  assert.equal(curveShape("smooth", 0.5), 0.5);
  assert.equal(curveShape("slow", 0.5), 0.25);
  assert.equal(curveShape("fast", 0.5), 0.75);
  // La valeur lue suit la forme du point de départ.
  const pts = [P(0, 1, 0, "slow"), P(1, 1, 1)];
  assert.equal(valueAtWhole(pts, 0.5), 0.25);
});

test("le muet automatisé : plage 0 à 1, texte « muet » ou « entendu »", () => {
  const r = rangeFor({ kind: "mute" });
  assert.equal(valueText(r, 1), "muet");
  assert.equal(valueText(r, 0), "entendu");
  assert.equal(targetLabel({ inserts: [] }, { nodes: [] }, { kind: "mute" }), "Muet");
});

import { copyLanePoints, pastePoints } from "../js/automation-model.js";

test("copier des points : positions relatives, borne par une plage, rien à copier = null", () => {
  const r = rangeFor({ kind: "pan" });
  const pts = [P(0, 1, -1), P(1, 1, 0), P(2, 1, 1, "step"), P(3, 1, 0)];
  const c = copyLanePoints(pts, "pan", r, [1, 1], [2, 1]);
  assert.deepEqual(c.points.map((p) => p.dpos), [[0, 1], [1, 1]]);
  assert.equal(c.points[1].curve, "step");
  assert.equal(copyLanePoints(pts, "pan", r, [10, 1], [12, 1]), null);
  assert.equal(copyLanePoints(pts, "pan", r).points.length, 4);
});

test("coller des points : remplace ce qui est entre le premier et le dernier point collé, garde le reste", () => {
  const r = rangeFor({ kind: "pan" });
  const clip = copyLanePoints([P(0, 1, -1), P(1, 1, 1)], "pan", r);
  const target = [P(0, 1, 0.5), P(5, 1, 0.1), P(6, 1, 0.2), P(9, 1, 0.9)];
  const out = pastePoints(target, clip, [5, 1], "pan", r);
  assert.deepEqual(out.map((p) => [p.pos[0], p.value]), [[0, 0.5], [5, -1], [6, 1], [9, 0.9]]);
  // Même position qu'un point existant : remplacé, jamais en double.
  assert.equal(new Set(out.map((p) => p.pos.join("/"))).size, out.length);
});

test("coller sur une autre sorte de cible : la valeur garde sa place dans la plage", () => {
  const pan = rangeFor({ kind: "pan" });
  const clip = copyLanePoints([P(0, 1, -1), P(1, 1, 1)], "pan", pan);
  const mute = rangeFor({ kind: "mute" });
  const out = pastePoints([], clip, [0, 1], "mute", mute);
  assert.deepEqual(out.map((p) => p.value), [0, 1]);
  const db = rangeFor({ kind: "gain" });
  const g = pastePoints([], clip, [0, 1], "gain", db);
  assert.equal(g[0].value, 0, "le bas de la plage en dB = -60 dB = 0 linéaire");
  assert.ok(Math.abs(g[1].value - 2.0) < 0.01, "le haut de la plage = +6 dB");
});
