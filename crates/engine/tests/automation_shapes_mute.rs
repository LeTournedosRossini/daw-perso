//! Formes de courbe d'automation (S, lente, rapide) et automation du muet.

use daw_engine::{AudioData, AutoCurve, AutoLane, AutoMode, AutoPoint, AutoTarget, Clip, Engine, GraphDesc, NodeParams, TrackFormat};

const SR: u32 = 48_000;

/// Une piste stéréo qui joue 1,0 constant, avec `lane` ; rend `blocks` blocs de 64 et rend les derniers échantillons (gauche).
fn last(lane: AutoLane, muted: bool, blocks: usize) -> f32 {
    let data = AudioData::new(SR, vec![vec![1.0f32; 40_000], vec![1.0f32; 40_000]]).unwrap();
    let mut g = GraphDesc::new();
    let t = g.add_track("t", TrackFormat::Stereo);
    g.add_clip(t, Clip::whole(data, 0));
    g.set_params(t, NodeParams { mute: muted, ..NodeParams::default() });
    g.set_automation(t, lane);
    let (mut engine, mut handle) = Engine::new(SR, 64);
    handle.load_graph(&g).unwrap();
    engine.process(&mut [0.0; 8], &mut [0.0; 8]);
    handle.send(daw_engine::Command::Play);
    let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 64]);
    for _ in 0..blocks {
        engine.process(&mut l, &mut r);
    }
    l[63]
}

fn gain(curve: AutoCurve) -> AutoLane {
    let a = AutoPoint { time: 0, value: 0.0, curve };
    AutoLane::new(AutoTarget::Gain, vec![a, AutoPoint::new(5120, 1.0)]).with_mode(AutoMode::Read)
}

#[test]
fn the_shapes_go_from_one_point_to_the_next_with_the_expected_curves() {
    // À mi-chemin : ligne 0,5 ; S 0,5 ; lente 0,25 ; rapide 0,75 ; palier 0.
    let l = gain(AutoCurve::Linear);
    assert_eq!(l.value_at(2560), 0.5);
    assert_eq!(gain(AutoCurve::Smooth).value_at(2560), 0.5);
    assert_eq!(gain(AutoCurve::Slow).value_at(2560), 0.25);
    assert_eq!(gain(AutoCurve::Fast).value_at(2560), 0.75);
    assert_eq!(gain(AutoCurve::Step).value_at(2560), 0.0);
    // Aux extrémités elles valent les points ; elles sont croissantes.
    for c in [AutoCurve::Smooth, AutoCurve::Slow, AutoCurve::Fast] {
        let lane = gain(c);
        assert_eq!(lane.value_at(0), 0.0);
        assert_eq!(lane.value_at(5120), 1.0);
        let mut prev = -1.0;
        for t in (0..=5120).step_by(64) {
            let v = lane.value_at(t);
            assert!(v >= prev, "{c:?} croissante");
            prev = v;
        }
    }
    // Et le moteur les joue : à l'échantillon 2559 (40 blocs de 64) la sortie est la valeur de la courbe.
    for c in [AutoCurve::Linear, AutoCurve::Smooth, AutoCurve::Slow, AutoCurve::Fast] {
        let out = last(gain(c), false, 40);
        let want = gain(c).value_at(2559) as f32;
        assert!((out - want).abs() < 1e-5, "{c:?} : {out} au lieu de {want}");
    }
    let (slow, lin, fast) = (last(gain(AutoCurve::Slow), false, 40), last(gain(AutoCurve::Linear), false, 40), last(gain(AutoCurve::Fast), false, 40));
    assert!(slow < lin && lin < fast, "lente < ligne < rapide : {slow} {lin} {fast}");
    assert_eq!(AutoCurve::from_name("smooth"), Some(AutoCurve::Smooth));
    assert_eq!(AutoCurve::from_name("zigzag"), None);
    for c in [AutoCurve::Linear, AutoCurve::Step, AutoCurve::Smooth, AutoCurve::Slow, AutoCurve::Fast] {
        assert_eq!(AutoCurve::from_name(c.name()), Some(c));
    }
}

#[test]
fn the_mute_curve_silences_the_track_and_gives_it_back() {
    let mute = |pts: Vec<AutoPoint>| AutoLane::new(AutoTarget::Mute, pts);
    // Toujours entendu, toujours muet.
    assert!((last(mute(vec![AutoPoint::step(0, 0.0)]), false, 40) - 1.0).abs() < 1e-6);
    assert_eq!(last(mute(vec![AutoPoint::step(0, 1.0)]), false, 40), 0.0);
    // Muet à partir de l'échantillon 1 000 : à 2 559 la rampe de 5 ms est finie.
    assert_eq!(last(mute(vec![AutoPoint::step(0, 0.0), AutoPoint::step(1000, 1.0)]), false, 40), 0.0);
    // Muet puis de nouveau entendu à 1 000.
    assert!((last(mute(vec![AutoPoint::step(0, 1.0), AutoPoint::step(1000, 0.0)]), false, 40) - 1.0).abs() < 1e-6);
    // Le muet manuel coupe aussi quand la courbe dit « entendu ».
    assert_eq!(last(mute(vec![AutoPoint::step(0, 0.0)]), true, 40), 0.0);
    // Courbe désactivée : sans effet.
    assert!((last(mute(vec![AutoPoint::step(0, 1.0)]).with_mode(AutoMode::Off), false, 40) - 1.0).abs() < 1e-6);
}

#[test]
fn the_mute_curve_gives_the_same_samples_for_any_block_size() {
    let render = |block: usize| {
        let data = AudioData::new(SR, vec![vec![1.0f32; 6000], vec![1.0f32; 6000]]).unwrap();
        let mut g = GraphDesc::new();
        let t = g.add_track("t", TrackFormat::Stereo);
        g.add_clip(t, Clip::whole(data, 0));
        g.set_automation(t, AutoLane::new(AutoTarget::Mute, vec![AutoPoint::step(0, 0.0), AutoPoint::step(1000, 1.0), AutoPoint::step(3000, 0.0)]));
        let (mut engine, mut handle) = Engine::new(SR, block);
        handle.load_graph(&g).unwrap();
        engine.process(&mut [0.0; 4], &mut [0.0; 4]);
        handle.send(daw_engine::Command::Play);
        let mut out = Vec::new();
        let (mut l, mut r) = (vec![0.0f32; block], vec![0.0f32; block]);
        while out.len() < 4096 {
            engine.process(&mut l, &mut r);
            out.extend_from_slice(&l);
        }
        out.truncate(4096);
        out
    };
    let a = render(64);
    for b in [1, 7, 100, 333] {
        assert_eq!(a, render(b), "bloc de {b}");
    }
    assert!(a[500] > 0.99 && a[2000] == 0.0 && a[3500] > 0.99, "muet entre 1 000 et 3 000");
}
