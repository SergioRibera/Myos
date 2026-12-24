//! Times the renderer on one thread and, given a directory, writes pictures
//! of every movement as PAM files (dark and light, both bodies):
//!
//! ```sh
//! cargo run --release -p myos-motion --example frames -- [directory]
//! ```
//!
//! With `MYOS_PACED` set it draws 30 pictures a second, as the app does: a
//! phone lowers its clock between them and each one takes longer.

use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use myos_core::muscle::Muscle;
use myos_motion::{BodyShape, FormatError, Movement, Paints, Renderer, Scene, Timing, View};

/// Time between the pictures of the app.
const PERIOD: Duration = Duration::from_nanos(1_000_000_000 / 30);

fn paints(movement: Movement, dark: bool) -> Paints {
    let (primary_muscles, secondary_muscles) = match movement {
        Movement::BodyweightSquat => (
            vec![Muscle::Quadriceps],
            vec![Muscle::Glutes, Muscle::Hamstrings],
        ),
        Movement::SeatedCableRow => (
            vec![Muscle::UpperBack],
            vec![Muscle::FrontDeltoids, Muscle::Biceps],
        ),
        Movement::DumbbellBenchPress => (
            vec![Muscle::Chest],
            vec![Muscle::FrontDeltoids, Muscle::Triceps],
        ),
    };
    let accent = if dark {
        [0xc6, 0xf4, 0x32]
    } else {
        [0x5e, 0x80, 0x00]
    };
    Paints {
        skin: [0xd4, 0xd9, 0xdf],
        fabric: [0x40, 0x4a, 0x58],
        primary: accent,
        secondary: [0x37, 0xbf, 0xc4],
        equipment: [
            [0x46, 0x50, 0x5c],
            accent,
            [0x56, 0x62, 0x71],
            [0x2b, 0x31, 0x3a],
            [0xc4, 0xd0, 0xde],
        ],
        shadow: ([0, 0, 0], if dark { 120 } else { 60 }),
        primary_muscles,
        secondary_muscles,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = std::env::args().nth(1);
    let mut renderer = Renderer::default();
    for (width, height) in [(360, 280), (720, 560), (1080, 840)] {
        for movement in Movement::ALL {
            measure(&mut renderer, movement, width, height)?;
        }
    }
    let Some(directory) = directory else {
        return Ok(());
    };
    for movement in Movement::ALL {
        for (shape, name) in [(BodyShape::Female, "f"), (BodyShape::Male, "m")] {
            let scene = Scene::load(movement, shape)?;
            for (turn, yaw) in [
                ("best", scene.clip.framing.yaw),
                ("side", 90.),
                ("front", 0.),
            ] {
                for (index, part) in [0., 0.3, 0.5].into_iter().enumerate() {
                    let view = View {
                        yaw,
                        pitch: scene.clip.framing.pitch,
                        width: 720,
                        height: 560,
                    };
                    let seconds = part * scene.clip.duration();
                    let (picture, _) = renderer.draw(
                        &scene,
                        seconds,
                        view,
                        &paints(movement, shape == BodyShape::Female),
                    );
                    let file = format!("{}-{name}-{turn}-{index}.pam", movement.slug());
                    let mut out = std::fs::File::create(Path::new(&directory).join(file))?;
                    write!(
                        out,
                        "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
                        picture.width, picture.height
                    )?;
                    out.write_all(&picture.pixels)?;
                }
            }
        }
    }
    Ok(())
}

fn measure(
    renderer: &mut Renderer,
    movement: Movement,
    width: usize,
    height: usize,
) -> Result<(), FormatError> {
    let scene = Scene::load(movement, BodyShape::Female)?;
    let paints = paints(movement, true);
    let view = View {
        yaw: scene.clip.framing.yaw,
        pitch: scene.clip.framing.pitch,
        width,
        height,
    };
    let mut total = Timing::default();
    let mut frames = 0;
    let paced = std::env::var_os("MYOS_PACED").is_some();
    let rounds = if paced { 1 } else { 4 };
    for _ in 0..rounds {
        for frame in 0..scene.clip.frames - 1 {
            let start = Instant::now();
            let (_, timing) = renderer.draw(&scene, frame as f32 / 30., view, &paints);
            total.skin += timing.skin;
            total.raster += timing.raster;
            total.resolve += timing.resolve;
            frames += 1;
            if paced {
                std::thread::sleep(PERIOD.saturating_sub(start.elapsed()));
            }
        }
    }
    let mean = |time: Duration| time.as_secs_f64() * 1000. / f64::from(frames);
    println!(
        "{width}x{height} {:22} skin {:.3} ms  raster {:.3} ms  resolve {:.3} ms  total {:.3} ms",
        movement.slug(),
        mean(total.skin),
        mean(total.raster),
        mean(total.resolve),
        mean(total.total()),
    );
    Ok(())
}
