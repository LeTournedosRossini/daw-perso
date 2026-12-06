//! Temps musical exact et carte des tempos.
//!
//! Décision (CLAUDE.md §12, reprise de Scorsaire) : une position musicale est une **fraction exacte de ronde**
//! ([`Frac`], paire réduite `n/d`) : noire `1/4`, croche de triolet `1/12`. L'égalité est exacte, sans tolérance. Les
//! échantillons n'apparaissent qu'à la sortie ([`TempoMap::to_samples`], arrondi au plus proche) et les ticks MIDI
//! aussi ([`TempoMap::to_ticks`]).
//!
//! Le tempo est un **rationnel** de noires par minute ([`Tempo`]) : 140 est exact, 133,33… s'écrit 400/3. Tout le calcul
//! de conversion se fait en entiers (rationnels 128 bits), sans flottants : le résultat est identique sur toutes les
//! plateformes. Un dépassement d'entier est signalé par `None`, jamais ignoré.
//!
//! Limites actuelles : tempos par paliers (pas de rampes), chiffrages qui changent seulement en début de mesure,
//! positions non négatives.

use std::cmp::Ordering;

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// Rationnel positif interne (calculs intermédiaires). Toujours réduit, dénominateur non nul.
#[derive(Clone, Copy, Debug)]
struct Rat {
    n: u128,
    d: u128,
}

impl Rat {
    fn new(n: u128, d: u128) -> Option<Rat> {
        if d == 0 {
            return None;
        }
        let g = gcd(n, d).max(1);
        Some(Rat { n: n / g, d: d / g })
    }
    fn int(n: u128) -> Rat {
        Rat { n, d: 1 }
    }
    fn add(self, o: Rat) -> Option<Rat> {
        Rat::new(self.n.checked_mul(o.d)?.checked_add(o.n.checked_mul(self.d)?)?, self.d.checked_mul(o.d)?)
    }
    fn sub(self, o: Rat) -> Option<Rat> {
        Rat::new(self.n.checked_mul(o.d)?.checked_sub(o.n.checked_mul(self.d)?)?, self.d.checked_mul(o.d)?)
    }
    fn mul(self, o: Rat) -> Option<Rat> {
        // Réduction croisée d'abord : limite les dépassements.
        let (g1, g2) = (gcd(self.n, o.d).max(1), gcd(o.n, self.d).max(1));
        Rat::new((self.n / g1).checked_mul(o.n / g2)?, (self.d / g2).checked_mul(o.d / g1)?)
    }
    fn div(self, o: Rat) -> Option<Rat> {
        if o.n == 0 {
            return None;
        }
        self.mul(Rat { n: o.d, d: o.n })
    }
    fn cmp(self, o: Rat) -> Option<Ordering> {
        Some(self.n.checked_mul(o.d)?.cmp(&o.n.checked_mul(self.d)?))
    }
    /// Entier le plus proche (moitié vers le haut).
    fn round(self) -> u128 {
        let (q, r) = (self.n / self.d, self.n % self.d);
        if r >= self.d - r {
            q + 1
        } else {
            q
        }
    }
    fn frac(self) -> Option<Frac> {
        Some(Frac { n: u64::try_from(self.n).ok()?, d: u64::try_from(self.d).ok()? })
    }
    /// Arrondi à 1/65 536 d'échantillon près : borne la taille des dénominateurs quand on additionne beaucoup de tronçons de tempos
    /// différents (un accélérando), sans changer l'échantillon entier le plus proche (erreur ≤ 8·10⁻⁶ par tronçon, déterministe).
    fn quantized(self) -> Option<Rat> {
        const Q: u128 = 65_536;
        let scaled = self.n.checked_mul(Q)?;
        Rat::new((scaled + self.d / 2) / self.d, Q)
    }
}

/// Fraction exacte de ronde, non négative, toujours réduite.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Frac {
    n: u64,
    d: u64,
}

impl Frac {
    pub const ZERO: Frac = Frac { n: 0, d: 1 };
    /// Une ronde.
    pub const WHOLE: Frac = Frac { n: 1, d: 1 };

    /// `n/d` réduite ; `None` si `d` est nul.
    pub fn new(n: u64, d: u64) -> Option<Frac> {
        Rat::new(n as u128, d as u128)?.frac()
    }
    pub fn num(&self) -> u64 {
        self.n
    }
    pub fn den(&self) -> u64 {
        self.d
    }
    fn rat(self) -> Rat {
        Rat { n: self.n as u128, d: self.d as u128 }
    }
    pub fn checked_add(self, o: Frac) -> Option<Frac> {
        self.rat().add(o.rat())?.frac()
    }
    /// `None` si le résultat serait négatif.
    pub fn checked_sub(self, o: Frac) -> Option<Frac> {
        self.rat().sub(o.rat())?.frac()
    }
    /// Multiple de `grid` le plus proche (moitié vers le haut) ; `None` si `grid` est nul ou en cas de dépassement.
    pub fn snap_to(self, grid: Frac) -> Option<Frac> {
        if grid.n == 0 {
            return None;
        }
        let k = self.rat().div(grid.rat())?.round();
        grid.rat().mul(Rat::int(k))?.frac()
    }
    /// Valeur approchée (affichage, interpolation ; jamais pour comparer).
    pub fn as_f64(&self) -> f64 {
        self.n as f64 / self.d as f64
    }
    pub fn checked_mul_int(self, k: u64) -> Option<Frac> {
        self.rat().mul(Rat::int(k as u128))?.frac()
    }
}

impl PartialOrd for Frac {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Frac {
    fn cmp(&self, other: &Self) -> Ordering {
        // u64 × u64 tient toujours dans un u128.
        (self.n as u128 * other.d as u128).cmp(&(other.n as u128 * self.d as u128))
    }
}

/// Tempo en noires par minute, rationnel `num/den`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tempo {
    num: u32,
    den: u32,
}

impl Tempo {
    pub fn new(num: u32, den: u32) -> Option<Tempo> {
        (num != 0 && den != 0).then(|| {
            let g = gcd(num as u128, den as u128) as u32;
            Tempo { num: num / g, den: den / g }
        })
    }
    /// Tempo entier en noires par minute.
    pub fn bpm(bpm: u32) -> Option<Tempo> {
        Tempo::new(bpm, 1)
    }
    pub fn num(&self) -> u32 {
        self.num
    }
    pub fn den(&self) -> u32 {
        self.den
    }
    pub fn as_f64(&self) -> f64 {
        self.num as f64 / self.den as f64
    }
    /// Échantillons par ronde : `4 noires × 60 s ÷ tempo × fréquence`.
    fn samples_per_whole(&self, sample_rate: u32) -> Option<Rat> {
        Rat::new(sample_rate as u128 * 240 * self.den as u128, self.num as u128)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum TempoError {
    /// Le tempo initial (position 0) ne peut pas être supprimé.
    CannotRemoveFirst,
    NotFound,
}

/// Pas d'un **accélérando / ralentendo** : le tempo y change par paliers de 1/16 de ronde (une double croche), au plus [`RAMP_MAX_STEPS`]
/// paliers par tronçon. Les paliers sont des tempos rationnels exacts : toutes les conversions restent exactes et identiques partout.
pub const RAMP_STEP: (u64, u64) = (1, 16);
pub const RAMP_MAX_STEPS: u64 = 256;

/// Le tempo `a` + (`b` − `a`) × `j`/`n`, rationnel exact (réduit) ; si le résultat ne tient pas dans un [`Tempo`], arrondi au millième de noire.
fn tempo_lerp(a: Tempo, b: Tempo, j: u64, n: u64) -> Option<Tempo> {
    let (j, n) = (j as u128, n as u128);
    let num = a.num as u128 * b.den as u128 * (n - j) + b.num as u128 * a.den as u128 * j;
    let den = a.den as u128 * b.den as u128 * n;
    let g = gcd(num, den).max(1);
    let (num, den) = (num / g, den / g);
    match (u32::try_from(num), u32::try_from(den)) {
        (Ok(n), Ok(d)) => Tempo::new(n, d),
        _ => {
            let milli = (num * 1000 + den / 2) / den;
            Tempo::new(u32::try_from(milli).ok()?.max(1), 1000)
        }
    }
}

/// Carte des tempos : un tempo par palier, le premier à la position 0. Un palier peut être **progressif** (`ramp`) : le tempo glisse alors
/// de celui du palier à celui du palier suivant, par petits paliers dérivés (voir [`RAMP_STEP`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TempoMap {
    /// Triés par position strictement croissante ; `[0].0 == Frac::ZERO`. Ce que l'utilisateur a posé.
    changes: Vec<(Frac, Tempo)>,
    /// Positions (parmi `changes`) dont le palier glisse vers le suivant. Triées.
    ramps: Vec<Frac>,
    /// Les paliers **effectifs** : `changes` plus les paliers générés par les tronçons progressifs. Dérivé, refait à chaque modification.
    eff: Vec<(Frac, Tempo)>,
}

impl TempoMap {
    pub fn new(initial: Tempo) -> TempoMap {
        TempoMap { changes: vec![(Frac::ZERO, initial)], ramps: Vec::new(), eff: vec![(Frac::ZERO, initial)] }
    }

    /// Ce que l'utilisateur a posé (les marqueurs de tempo) : sans les paliers générés par les tronçons progressifs.
    pub fn changes(&self) -> &[(Frac, Tempo)] {
        &self.changes
    }

    /// Les paliers effectifs, générés compris (c'est ce qui sert aux conversions).
    pub fn effective(&self) -> &[(Frac, Tempo)] {
        &self.eff
    }

    /// Le palier posé à `at` glisse-t-il vers le suivant ?
    pub fn is_ramp(&self, at: Frac) -> bool {
        self.ramps.contains(&at)
    }

    /// Rend progressif (ou non) le palier posé à `at`. `NotFound` : pas de palier à cette position, ou (pour l'activer) pas de palier après lui.
    pub fn set_ramp(&mut self, at: Frac, on: bool) -> Result<(), TempoError> {
        let i = self.changes.binary_search_by(|(p, _)| p.cmp(&at)).map_err(|_| TempoError::NotFound)?;
        if on && i + 1 >= self.changes.len() {
            return Err(TempoError::NotFound);
        }
        match (on, self.ramps.binary_search(&at)) {
            (true, Err(k)) => self.ramps.insert(k, at),
            (false, Ok(k)) => {
                self.ramps.remove(k);
            }
            _ => {}
        }
        self.rebuild();
        Ok(())
    }

    fn rebuild(&mut self) {
        let mut eff: Vec<(Frac, Tempo)> = Vec::with_capacity(self.changes.len());
        for (i, &(start, tempo)) in self.changes.iter().enumerate() {
            eff.push((start, tempo));
            let (Some(&(end, next)), true) = (self.changes.get(i + 1), self.ramps.contains(&start)) else { continue };
            let Some(len) = end.checked_sub(start) else { continue };
            // Nombre de paliers : un par pas de 1/16 de ronde, entre 2 et le maximum.
            let n = (len.rat().div(Frac::new(RAMP_STEP.0, RAMP_STEP.1).expect("1/16").rat()).map_or(2, |q| (q.n / q.d) as u64)).clamp(2, RAMP_MAX_STEPS);
            for j in 1..n {
                let (Some(t), Some(at)) = (tempo_lerp(tempo, next, j, n), Frac::new(j, n).and_then(|x| x.rat().mul(len.rat())).and_then(|x| x.frac()).and_then(|x| start.checked_add(x))) else { break };
                if at < end && eff.last().is_none_or(|l| l.0 < at) && eff.last().is_none_or(|l| l.1 != t) {
                    eff.push((at, t));
                }
            }
        }
        self.eff = eff;
    }

    /// Pose un tempo à `at` (remplace celui qui s'y trouve déjà).
    pub fn set_tempo(&mut self, at: Frac, tempo: Tempo) {
        match self.changes.binary_search_by(|(p, _)| p.cmp(&at)) {
            Ok(i) => self.changes[i].1 = tempo,
            Err(i) => self.changes.insert(i, (at, tempo)),
        }
        self.rebuild();
    }

    pub fn remove_tempo(&mut self, at: Frac) -> Result<(), TempoError> {
        if at == Frac::ZERO {
            return Err(TempoError::CannotRemoveFirst);
        }
        let i = self.changes.binary_search_by(|(p, _)| p.cmp(&at)).map_err(|_| TempoError::NotFound)?;
        self.changes.remove(i);
        self.ramps.retain(|r| *r != at);
        self.rebuild();
        Ok(())
    }

    pub fn tempo_at(&self, pos: Frac) -> Tempo {
        let i = self.eff.partition_point(|(p, _)| *p <= pos);
        self.eff[i - 1].1
    }

    /// Avec des tronçons progressifs on arrondit le cumul (voir `Rat::quantized`) ; sans, tout reste exact.
    fn settle(&self, acc: Rat) -> Option<Rat> {
        if self.eff.len() == self.changes.len() { Some(acc) } else { acc.quantized() }
    }

    /// Position musicale → échantillon (arrondi au plus proche). `None` si dépassement d'entier.
    pub fn to_samples(&self, pos: Frac, sample_rate: u32) -> Option<u64> {
        let mut acc = Rat::int(0);
        for (i, (start, tempo)) in self.eff.iter().enumerate() {
            let spw = tempo.samples_per_whole(sample_rate)?;
            let end = self.eff.get(i + 1).map(|c| c.0);
            match end {
                Some(e) if pos >= e => acc = self.settle(acc.add(e.checked_sub(*start)?.rat().mul(spw)?)?)?,
                _ => return u64::try_from(acc.add(pos.checked_sub(*start)?.rat().mul(spw)?)?.round()).ok(),
            }
        }
        None
    }

    /// Échantillon → position musicale **exacte** (le rationnel n'est pas arrondi). `None` si dépassement.
    pub fn to_frac(&self, sample: u64, sample_rate: u32) -> Option<Frac> {
        let s = Rat::int(sample as u128);
        let mut acc = Rat::int(0);
        for (i, (start, tempo)) in self.eff.iter().enumerate() {
            let spw = tempo.samples_per_whole(sample_rate)?;
            if let Some(next) = self.eff.get(i + 1) {
                let end = acc.add(next.0.checked_sub(*start)?.rat().mul(spw)?)?;
                if s.cmp(end)? != Ordering::Less {
                    acc = self.settle(end)?;
                    continue;
                }
            }
            return start.rat().add(s.sub(acc)?.div(spw)?)?.frac();
        }
        None
    }

    /// Ticks MIDI (`ppq` ticks par noire), arrondis au plus proche.
    pub fn to_ticks(pos: Frac, ppq: u32) -> Option<u64> {
        u64::try_from(pos.rat().mul(Rat::int(4 * ppq as u128))?.round()).ok()
    }

    pub fn from_ticks(ticks: u64, ppq: u32) -> Option<Frac> {
        Frac::new(ticks, 4 * ppq as u64)
    }

    /// Aimante un échantillon sur la grille `grid` (fraction de ronde) la plus proche, dans le temps musical (donc
    /// correct à travers les changements de tempo). Retourne l'échantillon aimanté.
    pub fn snap(&self, sample: u64, grid: Frac, sample_rate: u32) -> Option<u64> {
        let pos = self.to_frac(sample, sample_rate)?.rat();
        let k = pos.div(grid.rat())?.round();
        let on_grid = grid.rat().mul(Rat::int(k))?.frac()?;
        self.to_samples(on_grid, sample_rate)
    }
}

/// Chiffrage : `num` temps de `1/den` de ronde. `den` doit être une puissance de deux.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meter {
    num: u32,
    den: u32,
}

impl Meter {
    pub fn new(num: u32, den: u32) -> Option<Meter> {
        (num != 0 && den.is_power_of_two()).then_some(Meter { num, den })
    }
    pub fn num(&self) -> u32 {
        self.num
    }
    pub fn den(&self) -> u32 {
        self.den
    }
    /// Longueur d'une mesure en rondes.
    pub fn bar_len(&self) -> Frac {
        Frac::new(self.num as u64, self.den as u64).expect("den non nul")
    }
    pub fn beat_len(&self) -> Frac {
        Frac::new(1, self.den as u64).expect("den non nul")
    }
}

/// Carte des chiffrages : un chiffrage par palier, à des numéros de mesure (la première mesure est la 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeterMap {
    /// Triés par numéro de mesure strictement croissant ; `[0].0 == 0`.
    changes: Vec<(u32, Meter)>,
    /// Mesures **raccourcies** : (numéro de mesure, longueur en rondes), triées. Une mesure raccourcie dure moins que son chiffrage ne le
    /// dit (le chiffrage suivant commence au milieu de la mesure « normale » : c'est un changement de chiffrage en milieu de mesure).
    short: Vec<(u32, Frac)>,
}

impl MeterMap {
    pub fn new(initial: Meter) -> MeterMap {
        MeterMap { changes: vec![(0, initial)], short: Vec::new() }
    }

    /// Les mesures raccourcies (numéro, longueur en rondes).
    pub fn short_bars(&self) -> &[(u32, Frac)] {
        &self.short
    }

    /// Longueur de la mesure `bar` : la longueur donnée si elle est raccourcie, sinon celle de son chiffrage.
    pub fn bar_len_of(&self, bar: u32) -> Frac {
        self.short.iter().find(|(b, _)| *b == bar).map_or_else(|| self.meter_at_bar(bar).bar_len(), |(_, l)| *l)
    }

    /// Raccourcit la mesure `bar` à `len` rondes (`None` : la remet à la longueur de son chiffrage). Refusé si `len` est nulle ou n'est pas
    /// plus courte que la mesure normale.
    pub fn set_short_bar(&mut self, bar: u32, len: Option<Frac>) -> bool {
        match len {
            None => {
                self.short.retain(|(b, _)| *b != bar);
                true
            }
            Some(l) => {
                if l == Frac::ZERO || l >= self.meter_at_bar(bar).bar_len() {
                    return false;
                }
                match self.short.binary_search_by(|(b, _)| b.cmp(&bar)) {
                    Ok(i) => self.short[i].1 = l,
                    Err(i) => self.short.insert(i, (bar, l)),
                }
                true
            }
        }
    }

    /// Les tronçons de mesures de même longueur, dans l'ordre : (première mesure, nombre de mesures, longueur d'une mesure). Le dernier est
    /// ouvert (nombre `u32::MAX`). Une mesure raccourcie forme un tronçon d'une mesure.
    fn runs(&self) -> Vec<(u32, u32, Frac)> {
        let mut out = Vec::new();
        for (i, (b, m)) in self.changes.iter().enumerate() {
            let end = self.changes.get(i + 1).map_or(u32::MAX, |c| c.0);
            let mut cur = *b;
            for (sb, sl) in self.short.iter().filter(|(sb, _)| *sb >= *b && *sb < end) {
                if *sb > cur {
                    out.push((cur, *sb - cur, m.bar_len()));
                }
                out.push((*sb, 1, *sl));
                cur = *sb + 1;
            }
            if end == u32::MAX {
                out.push((cur, u32::MAX, m.bar_len()));
            } else if end > cur {
                out.push((cur, end - cur, m.bar_len()));
            }
        }
        out
    }

    pub fn changes(&self) -> &[(u32, Meter)] {
        &self.changes
    }

    /// Pose un chiffrage à partir de la mesure `bar` (remplace celui qui s'y trouve).
    pub fn set_meter(&mut self, bar: u32, meter: Meter) {
        match self.changes.binary_search_by(|(b, _)| b.cmp(&bar)) {
            Ok(i) => self.changes[i].1 = meter,
            Err(i) => self.changes.insert(i, (bar, meter)),
        }
    }

    /// Retire le changement de chiffrage posé à la mesure `bar` (le premier ne se retire pas). `false` : rien à retirer.
    pub fn remove_meter(&mut self, bar: u32) -> bool {
        match self.changes.binary_search_by(|(b, _)| b.cmp(&bar)) {
            Ok(i) if i > 0 => {
                self.changes.remove(i);
                true
            }
            _ => false,
        }
    }

    pub fn meter_at_bar(&self, bar: u32) -> Meter {
        let i = self.changes.partition_point(|(b, _)| *b <= bar);
        self.changes[i - 1].1
    }

    /// Position du début de la mesure `bar`.
    pub fn bar_start(&self, bar: u32) -> Option<Frac> {
        let mut pos = Frac::ZERO;
        for (first, count, len) in self.runs() {
            if bar <= first {
                break;
            }
            let n = (bar - first).min(count);
            pos = pos.checked_add(len.checked_mul_int(n as u64)?)?;
            if bar - first <= count {
                break;
            }
        }
        Some(pos)
    }

    /// (numéro de mesure, position dans la mesure) d'une position absolue.
    pub fn locate(&self, pos: Frac) -> Option<(u32, Frac)> {
        let mut start = Frac::ZERO;
        for (first, count, len) in self.runs() {
            if count != u32::MAX {
                let end = start.checked_add(len.checked_mul_int(count as u64)?)?;
                if pos >= end {
                    start = end;
                    continue;
                }
            }
            // La mesure est dans ce tronçon : combien de mesures entières depuis `start` ?
            let rel = pos.checked_sub(start)?;
            let q = rel.rat().div(len.rat())?;
            let k = u64::try_from(q.n / q.d).ok()?; // mesures entières écoulées
            let bar = first + u32::try_from(k).ok()?;
            let within = rel.checked_sub(len.checked_mul_int(k)?)?;
            return Some((bar, within));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: u32 = 48_000;

    fn f(n: u64, d: u64) -> Frac {
        Frac::new(n, d).unwrap()
    }
    fn bpm(b: u32) -> Tempo {
        Tempo::bpm(b).unwrap()
    }

    #[test]
    fn fractions_are_reduced_and_exact() {
        assert_eq!(f(2, 8), f(1, 4));
        assert_eq!((f(1, 4).num(), f(1, 4).den()), (1, 4));
        assert_eq!(f(0, 7), Frac::ZERO);
        assert_eq!(Frac::new(1, 0), None);
        // Un triolet de croches = une noire, sans tolérance.
        assert_eq!(f(1, 12).checked_mul_int(3), Some(f(1, 4)));
        assert_eq!(f(1, 3).checked_add(f(1, 6)), Some(f(1, 2)));
        assert_eq!(f(1, 4).checked_sub(f(1, 3)), None);
        assert!(f(1, 3) < f(1, 2) && f(2, 3) > f(3, 5) && f(2, 4) == f(1, 2));
        assert_eq!(f(u64::MAX, 1).checked_add(f(1, 1)), None);
        assert_eq!(f(5, 16).snap_to(f(1, 8)), Some(f(3, 8))); // 2,5 croches : moitié vers le haut
        assert_eq!(f(1, 5).snap_to(f(1, 16)), Some(f(3, 16)));
        assert_eq!(f(1, 5).snap_to(Frac::ZERO), None);
    }

    #[test]
    fn constant_tempo_conversions() {
        let m = TempoMap::new(bpm(120)); // une ronde = 2 s
        assert_eq!(m.to_samples(Frac::WHOLE, SR), Some(96_000));
        assert_eq!(m.to_samples(f(1, 4), SR), Some(24_000));
        assert_eq!(m.to_samples(Frac::ZERO, SR), Some(0));
        assert_eq!(m.to_frac(24_000, SR), Some(f(1, 4)));
        assert_eq!(m.to_frac(12_000, SR), Some(f(1, 8)));
        // 133,33… bpm (400/3) : exact en rationnel.
        let m = TempoMap::new(Tempo::new(400, 3).unwrap());
        assert_eq!(m.to_samples(f(1, 4), SR), Some(21_600));
    }

    #[test]
    fn tempo_changes_accumulate_exactly() {
        let mut m = TempoMap::new(bpm(120));
        m.set_tempo(Frac::WHOLE, bpm(60)); // dès la 2e ronde : 4 s par ronde
        assert_eq!(m.to_samples(Frac::WHOLE, SR), Some(96_000));
        assert_eq!(m.to_samples(f(3, 2), SR), Some(96_000 + 96_000));
        assert_eq!(m.to_samples(f(2, 1), SR), Some(96_000 + 192_000));
        assert_eq!(m.tempo_at(f(1, 2)), bpm(120));
        assert_eq!(m.tempo_at(Frac::WHOLE), bpm(60));
        assert_eq!(m.to_frac(96_000 + 48_000, SR), Some(f(5, 4)));
        // Remplacement au même endroit, suppression, premier palier protégé.
        m.set_tempo(Frac::WHOLE, bpm(240));
        assert_eq!(m.changes().len(), 2);
        assert_eq!(m.to_samples(f(2, 1), SR), Some(96_000 + 48_000));
        assert_eq!(m.remove_tempo(Frac::ZERO), Err(TempoError::CannotRemoveFirst));
        assert_eq!(m.remove_tempo(f(1, 3)), Err(TempoError::NotFound));
        m.remove_tempo(Frac::WHOLE).unwrap();
        assert_eq!(m.to_samples(f(2, 1), SR), Some(192_000));
    }

    #[test]
    fn samples_round_trip_through_musical_time() {
        let mut m = TempoMap::new(Tempo::new(1_000, 7).unwrap());
        m.set_tempo(f(3, 8), Tempo::new(97, 1).unwrap());
        m.set_tempo(f(5, 3), bpm(173));
        for rate in [44_100, 48_000, 96_000] {
            for s in (0..2_000_000u64).step_by(9_973).chain([0, 1, 2, 3, 1_999_999]) {
                let p = m.to_frac(s, rate).unwrap();
                assert_eq!(m.to_samples(p, rate), Some(s), "{s} à {rate} Hz");
            }
        }
    }

    #[test]
    fn musical_order_is_sample_order() {
        let mut m = TempoMap::new(bpm(90));
        m.set_tempo(f(1, 2), bpm(200));
        let mut last = 0;
        for k in 0..400u64 {
            let s = m.to_samples(f(k, 64), SR).unwrap();
            assert!(s >= last);
            last = s;
        }
    }

    #[test]
    fn midi_ticks() {
        assert_eq!(TempoMap::to_ticks(f(1, 4), 960), Some(960));
        assert_eq!(TempoMap::to_ticks(f(1, 12), 960), Some(320)); // croche de triolet
        assert_eq!(TempoMap::to_ticks(f(1, 64), 960), Some(60));
        assert_eq!(TempoMap::from_ticks(960, 960), Some(f(1, 4)));
        // Valeur qui ne tombe pas juste : arrondi au plus proche.
        assert_eq!(TempoMap::to_ticks(f(1, 7), 960), Some(549)); // 548,57
    }

    #[test]
    fn snapping_follows_the_tempo_map() {
        let mut m = TempoMap::new(bpm(120));
        m.set_tempo(Frac::WHOLE, bpm(60));
        let eighth = f(1, 8);
        // Croche à 120 : 12 000 échantillons.
        assert_eq!(m.snap(11_000, eighth, SR), Some(12_000));
        assert_eq!(m.snap(5_000, eighth, SR), Some(0));
        // Après le changement : croche = 24 000 échantillons.
        assert_eq!(m.snap(96_000 + 25_000, eighth, SR), Some(96_000 + 24_000));
        assert_eq!(m.snap(96_000 + 37_000, eighth, SR), Some(96_000 + 48_000));
    }

    #[test]
    fn overflow_is_reported_not_wrapped() {
        let m = TempoMap::new(bpm(120));
        assert_eq!(m.to_samples(Frac::new(u64::MAX, 1).unwrap(), u32::MAX), None);
        assert!(Tempo::new(0, 1).is_none() && Tempo::new(1, 0).is_none());
        assert_eq!(Tempo::new(240, 2), Tempo::bpm(120));
    }

    #[test]
    fn meters_and_bars() {
        let mut mm = MeterMap::new(Meter::new(4, 4).unwrap());
        assert_eq!(mm.bar_start(0), Some(Frac::ZERO));
        assert_eq!(mm.bar_start(3), Some(f(3, 1)));
        mm.set_meter(2, Meter::new(3, 4).unwrap()); // mesures 0,1 en 4/4 ; ensuite 3/4
        mm.set_meter(4, Meter::new(7, 8).unwrap());
        assert_eq!(mm.bar_start(2), Some(f(2, 1)));
        assert_eq!(mm.bar_start(3), Some(f(11, 4)));
        assert_eq!(mm.bar_start(4), Some(f(7, 2)));
        assert_eq!(mm.bar_start(5), Some(f(7, 2).checked_add(f(7, 8)).unwrap()));
        assert_eq!(mm.meter_at_bar(1), Meter::new(4, 4).unwrap());
        assert_eq!(mm.meter_at_bar(9), Meter::new(7, 8).unwrap());
        for bar in 0..12u32 {
            let s = mm.bar_start(bar).unwrap();
            assert_eq!(mm.locate(s), Some((bar, Frac::ZERO)), "début de mesure {bar}");
            let inside = s.checked_add(f(1, 8)).unwrap();
            assert_eq!(mm.locate(inside), Some((bar, f(1, 8))), "dans la mesure {bar}");
        }
        assert!(Meter::new(4, 3).is_none() && Meter::new(0, 4).is_none());
        assert_eq!(Meter::new(6, 8).unwrap().bar_len(), f(3, 4));
        assert_eq!(Meter::new(6, 8).unwrap().beat_len(), f(1, 8));
    }

    #[test]
    fn a_ramp_glides_from_one_tempo_to_the_next_with_exact_steps() {
        let mut m = TempoMap::new(bpm(120));
        m.set_tempo(f(2, 1), bpm(60)); // deux rondes plus loin : 60 bpm
        let plain = m.to_samples(f(3, 1), SR).unwrap();
        let flat2 = m.to_samples(f(2, 1), SR).unwrap();
        assert_eq!(m.set_ramp(f(1, 1), true), Err(TempoError::NotFound), "pas de palier à cette position");
        assert_eq!(m.set_ramp(f(2, 1), true), Err(TempoError::NotFound), "pas de palier après le dernier");
        m.set_ramp(Frac::ZERO, true).unwrap();
        assert!(m.is_ramp(Frac::ZERO));
        // Les marqueurs posés par l'utilisateur ne changent pas ; les paliers générés s'y ajoutent.
        assert_eq!(m.changes().len(), 2);
        assert!(m.effective().len() > 20, "{}", m.effective().len());
        // Le tempo décroît de 120 à 60 sans jamais remonter, et arrive exactement à 60 au marqueur suivant.
        let mut prev = f64::MAX;
        for (_, t) in m.effective() {
            assert!(t.as_f64() <= prev + 1e-9);
            prev = t.as_f64();
        }
        assert_eq!(m.effective()[0].1, bpm(120));
        assert_eq!(m.tempo_at(f(2, 1)), bpm(60));
        assert!(m.tempo_at(f(1, 1)).as_f64() > 80.0 && m.tempo_at(f(1, 1)).as_f64() < 100.0, "à mi-chemin ≈ 90 bpm");
        // Ralentir allonge : la 2e ronde finit plus tard qu'avec un palier net à 120 et plus tôt qu'à 60.
        let ramped = m.to_samples(f(2, 1), SR).unwrap();
        assert!(ramped > 2 * 96_000 && ramped < 2 * 192_000, "{ramped}");
        // Après le marqueur à 60 bpm, tout reste décalé de la même quantité qu'avant (palier constant).
        assert_eq!(m.to_samples(f(3, 1), SR).unwrap() - ramped, plain - flat2);
        // Aller-retour exact à travers la rampe (échantillon → temps musical → échantillon).
        for s in [0u64, 1, 777, 50_000, 123_456, 200_000, ramped, ramped + 5] {
            let back = m.to_frac(s, SR).and_then(|p| m.to_samples(p, SR)).unwrap();
            assert!(back.abs_diff(s) <= 1, "{s} → {back}");
        }
        // Retirer le palier progressif ou le tempo suivant remet un tempo constant.
        m.set_ramp(Frac::ZERO, false).unwrap();
        assert_eq!(m.effective().len(), 2);
        assert_eq!(m.to_samples(f(3, 1), SR).unwrap(), plain);
    }

    #[test]
    fn removing_the_next_tempo_drops_the_ramp_and_changes_are_not_polluted() {
        let mut m = TempoMap::new(bpm(100));
        m.set_tempo(f(1, 1), bpm(140));
        m.set_ramp(Frac::ZERO, true).unwrap();
        assert!(m.effective().len() > m.changes().len());
        m.remove_tempo(f(1, 1)).unwrap();
        assert_eq!(m.effective(), m.changes());
        assert_eq!(m.tempo_at(f(5, 1)), bpm(100));
    }

    #[test]
    fn a_shortened_bar_makes_the_next_meter_start_in_the_middle_of_a_normal_bar() {
        let mut m = MeterMap::new(Meter::new(4, 4).unwrap());
        // Mesure 2 (la troisième) raccourcie à 2 temps, puis 3/4 à partir de la mesure 3.
        assert!(m.set_short_bar(2, Some(f(1, 2))));
        m.set_meter(3, Meter::new(3, 4).unwrap());
        assert_eq!(m.bar_start(0), Some(Frac::ZERO));
        assert_eq!(m.bar_start(2), Some(f(2, 1)));
        assert_eq!(m.bar_start(3), Some(f(5, 2)), "la mesure raccourcie dure une demi-ronde");
        assert_eq!(m.bar_start(4), Some(f(13, 4)), "puis une mesure de 3/4");
        assert_eq!(m.bar_len_of(2), f(1, 2));
        assert_eq!(m.locate(f(9, 4)), Some((2, f(1, 4))));
        assert_eq!(m.locate(f(13, 5)), Some((3, f(1, 10))));
        assert_eq!(m.locate(f(13, 4)), Some((4, Frac::ZERO)));
        // Aller-retour mesure ↔ position sur plusieurs mesures.
        for bar in 0..12u32 {
            let start = m.bar_start(bar).unwrap();
            assert_eq!(m.locate(start), Some((bar, Frac::ZERO)), "mesure {bar}");
        }
        // Refus : plus longue que la mesure normale, nulle ; on peut la remettre normale.
        assert!(!m.set_short_bar(1, Some(f(1, 1))));
        assert!(!m.set_short_bar(1, Some(Frac::ZERO)));
        assert!(m.set_short_bar(2, None));
        assert_eq!(m.bar_start(3), Some(f(3, 1)));
        // Sans mesure raccourcie rien n'a changé pour les autres cartes.
        assert_eq!(MeterMap::new(Meter::new(7, 8).unwrap()).bar_start(2), Some(f(7, 4)));
    }
}
