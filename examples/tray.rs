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

fn menu(diamond: bool) -> Vec<Item> {
    vec![
        Item::Action {
            label: if diamond {
                "Show square"
            } else {
                "Show diamond"
            }
            .into(),
            checked: false,
        },
        Item::Action {
            label: "Diamond".into(),
            checked: diamond,
        },
        Item::Separator,
        Item::Action {
            label: "Quit".into(),
            checked: false,
        },
    ]
}

fn handle(
    tray: &mut Tray,
    diamond: &mut bool,
    event: Event,
) -> Result<bool, Box<dyn std::error::Error>> {
    writeln!(io::stdout(), "{event:?}")?;
    match event {
        Event::Click(_) | Event::Selected(0) => *diamond = !*diamond,
        Event::Selected(1) => *diamond = true,
        Event::Selected(_) => return Ok(false),
    }
    tray.update(
        &picture(*diamond),
        if *diamond { "Diamond" } else { "Square" },
        menu(*diamond),
    )?;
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

    let (tray, events) = Tray::start(&picture(false), "Square", menu(false))?;
    let mut diamond = false;

    #[cfg(target_os = "macos")]
    {
        use dispatch2::{MainThreadBound, run_on_main};
        let mut tray = MainThreadBound::new(tray, mtm);
        std::thread::spawn(move || {
            for event in events {
                let keep = run_on_main(|mtm| {
                    handle(tray.get_mut(mtm), &mut diamond, event).unwrap_or_else(|error| {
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
            if !handle(&mut tray, &mut diamond, event)? {
                break;
            }
        }
    }
    Ok(())
}
