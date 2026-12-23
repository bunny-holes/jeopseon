//! Run with `cargo run --features tray --example tray`. Click to swap shapes. Right-click to quit.

use jeopseon::tray::{Event, Icon, Item, Tray};
use std::io::{self, Write};

fn picture(diamond: bool) -> Icon {
    Icon::draw(|side, mask| {
        let n = usize::from(side);
        for (index, pixel) in mask.iter_mut().enumerate() {
            let x = (2 * (index % n) + 1).abs_diff(n);
            let y = (2 * (index / n) + 1).abs_diff(n);
            let inside = if diamond {
                x + y <= n - 2
            } else {
                x.max(y) < n * 3 / 4
            };
            if inside {
                *pixel = 255;
            }
        }
    })
}

fn click(
    tray: &mut Tray,
    diamond: &mut bool,
    event: Event,
) -> Result<bool, Box<dyn std::error::Error>> {
    match event {
        Event::Click(rect) => {
            writeln!(io::stdout(), "{rect:?}")?;
            *diamond = !*diamond;
            tray.update(
                &picture(*diamond),
                if *diamond { "Diamond" } else { "Square" },
            )?;
        }
        Event::Selected(index) => {
            writeln!(io::stdout(), "Selected({index})")?;
            return Ok(index != 2);
        }
    }
    Ok(true)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "macos")]
    let (app, mtm) = {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        let mtm = objc2::MainThreadMarker::new().ok_or("expected main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        (app, mtm)
    };

    let menu = vec![
        Item::Action {
            label: "Show icon".into(),
            checked: true,
        },
        Item::Separator,
        Item::Action {
            label: "Quit".into(),
            checked: false,
        },
    ];
    let (tray, events) = Tray::start(&picture(false), "Square", menu)?;
    let mut diamond = false;

    #[cfg(target_os = "macos")]
    {
        use dispatch2::{MainThreadBound, run_on_main};
        let mut tray = MainThreadBound::new(tray, mtm);
        std::thread::spawn(move || {
            for event in events {
                let keep = run_on_main(|mtm| {
                    click(tray.get_mut(mtm), &mut diamond, event).unwrap_or_else(|error| {
                        let _ = writeln!(io::stderr(), "{error}");
                        false
                    })
                });
                if !keep {
                    break;
                }
            }
            run_on_main(move |mtm| {
                drop(tray.into_inner(mtm));
                objc2_app_kit::NSApplication::sharedApplication(mtm).terminate(None);
            });
        });
        app.run();
    }

    #[cfg(not(target_os = "macos"))]
    {
        let mut tray = tray;
        for event in events {
            if !click(&mut tray, &mut diamond, event)? {
                break;
            }
        }
    }
    Ok(())
}
