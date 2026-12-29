//! Rendu hors écran piloté par `RUCHE_SCRIPT`, pour les tests visuels :
//! `wait 500; click 300 80; type abc; shot /tmp/a.png`

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{EventLoopProxy, Platform, PlatformError, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{EventLoopError, LogicalPosition, PhysicalSize, Rgb8Pixel};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

type Task = Box<dyn FnOnce() + Send>;
const W: u32 = 1160;
const H: u32 = 740;

struct Offscreen {
    window: Rc<MinimalSoftwareWindow>,
    tasks: Sender<Task>,
    start: Instant,
}

struct Proxy(Sender<Task>);

impl EventLoopProxy for Proxy {
    fn quit_event_loop(&self) -> Result<(), EventLoopError> {
        Ok(())
    }
    fn invoke_from_event_loop(&self, task: Task) -> Result<(), EventLoopError> {
        self.0.send(task).map_err(|_| EventLoopError::EventLoopTerminated)
    }
}

impl Platform for Offscreen {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
    fn new_event_loop_proxy(&self) -> Option<Box<dyn EventLoopProxy>> {
        Some(Box::new(Proxy(self.tasks.clone())))
    }
}

pub struct Screen(Rc<MinimalSoftwareWindow>, Receiver<Task>);

pub fn install() -> Screen {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let (tasks, inbox) = channel();
    let platform = Offscreen { window: window.clone(), tasks, start: Instant::now() };
    slint::platform::set_platform(Box::new(platform)).expect("une seule plateforme");
    Screen(window, inbox)
}

pub fn run(app: &crate::App, Screen(window, inbox): Screen) -> Result<(), Box<dyn std::error::Error>> {
    use slint::ComponentHandle;
    app.show()?;
    // `RUCHE_SCALE=2` : captures nettes sur les écrans haute définition.
    let scale: u32 = std::env::var("RUCHE_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    let width: u32 = std::env::var("RUCHE_WIDTH").ok().and_then(|s| s.parse().ok()).unwrap_or(W);
    let (w, h) = (width * scale, H * scale);
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale as f32 });
    window.set_size(PhysicalSize::new(w, h));
    let mut frame = vec![Rgb8Pixel::default(); (w * h) as usize];
    let mut spin = |ms: u64| {
        let end = Instant::now() + Duration::from_millis(ms);
        loop {
            while let Ok(task) = inbox.try_recv() {
                task();
            }
            slint::platform::update_timers_and_animations();
            window.request_redraw();
            window.draw_if_needed(|r| {
                r.render(&mut frame, w as usize);
            });
            if Instant::now() >= end {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        frame.clone()
    };
    for step in std::env::var("RUCHE_SCRIPT")?.split(';') {
        let words: Vec<&str> = step.split_whitespace().collect();
        match words[..] {
            ["wait", ms] => drop(spin(ms.parse()?)),
            ["click", x, y] => {
                let position = LogicalPosition::new(x.parse()?, y.parse()?);
                let button = PointerEventButton::Left;
                app.window().dispatch_event(WindowEvent::PointerMoved { position });
                app.window().dispatch_event(WindowEvent::PointerPressed { position, button });
                app.window().dispatch_event(WindowEvent::PointerReleased { position, button });
                spin(60);
            }
            ["hover", x, y] => {
                let position = LogicalPosition::new(x.parse()?, y.parse()?);
                app.window().dispatch_event(WindowEvent::PointerMoved { position });
                spin(700);
            }
            ["right", x, y] => {
                let position = LogicalPosition::new(x.parse()?, y.parse()?);
                let button = PointerEventButton::Right;
                app.window().dispatch_event(WindowEvent::PointerPressed { position, button });
                app.window().dispatch_event(WindowEvent::PointerReleased { position, button });
                spin(60);
            }
            ["down"] => {
                let text: slint::SharedString = slint::platform::Key::DownArrow.into();
                app.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                app.window().dispatch_event(WindowEvent::KeyReleased { text });
                spin(60);
            }
            ["scroll", x, y, dy] => {
                let position = LogicalPosition::new(x.parse()?, y.parse()?);
                app.window().dispatch_event(WindowEvent::PointerScrolled { position, delta_x: 0., delta_y: dy.parse()? });
                spin(60);
            }
            ["type", ..] => {
                for c in step.trim_start().trim_start_matches("type ").chars() {
                    app.window().dispatch_event(WindowEvent::KeyPressed { text: c.into() });
                    app.window().dispatch_event(WindowEvent::KeyReleased { text: c.into() });
                }
                spin(60);
            }
            ["shot", path] => {
                let data = spin(30);
                let mut enc = png::Encoder::new(std::fs::File::create(path)?, w, h);
                enc.set_color(png::ColorType::Rgb);
                enc.set_depth(png::BitDepth::Eight);
                let bytes: Vec<u8> = data.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
                enc.write_header()?.write_image_data(&bytes)?;
            }
            ["key", name] => {
                let text: slint::SharedString = if name == "esc" { slint::platform::Key::Escape.into() } else { name.into() };
                app.window().dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                app.window().dispatch_event(WindowEvent::KeyReleased { text });
                spin(60);
            }
            ["light"] => {
                app.global::<crate::Palette>().set_color_scheme(slint::language::ColorScheme::Light);
                spin(60);
            }
            [] => {}
            _ => return Err(format!("étape inconnue : {step}").into()),
        }
    }
    Ok(())
}
