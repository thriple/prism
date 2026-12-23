//! Render > Render Image (brief 69 part 5b): the picture at its own size,
//! from a copy of the scene, a bit every frame while the work goes on. It
//! is done at its number of samples or its time, whichever comes first,
//! and saves itself under the next free number.

use std::sync::mpsc::Receiver;

use prism_render::trace::{Lighting, Raw, Settings, TraceScene, Tracer};
use web_time::Instant;

use crate::render_live::{Reading, build, start_read};

/// The name pictures get when none is given.
pub const NAME: &str = "Renderpic";

/// What to render, copied when it starts.
pub struct Order {
    pub size: [u32; 2],
    pub style: prism_render::Style,
    pub camera: prism_render::Camera,
    pub lens: prism_render::camera::Lens,
    pub lighting: Lighting,
    pub settings: Settings,
    pub samples: u32,
    /// Seconds, if there is a limit.
    pub limit: Option<f64>,
    pub folder: String,
    pub name: String,
}

/// How it stands, for the bar.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub samples: u32,
    pub of: u32,
    /// Seconds so far, and the limit.
    pub time: f64,
    pub limit: Option<f64>,
    pub saving: bool,
}

pub enum Step {
    Going(Standing),
    /// Saved here, or why not.
    Done(Result<String, String>),
}

pub struct Final {
    order: Order,
    building: Option<Receiver<TraceScene>>,
    tracer: Tracer,
    /// Whether the GPU had room for the picture, once it has said.
    room: Option<Receiver<Option<String>>>,
    started: Option<Instant>,
    last: Option<Instant>,
    reading: Option<Reading>,
    writing: Option<Receiver<Result<String, String>>>,
    /// Finish Now was pressed.
    pub finish: bool,
}

/// The picture's size with its longer side `longest`, in the shape of a
/// viewport `w` by `h`.
pub fn size_of(longest: u32, [w, h]: [u32; 2]) -> [u32; 2] {
    let short = |a: u32, b: u32| {
        ((f64::from(longest) * f64::from(a) / f64::from(b.max(1))).round() as u32).max(1)
    };
    if w >= h {
        [longest, short(h, w)]
    } else {
        [short(w, h), longest]
    }
}

/// A name as a file may have it.
pub fn clean(name: &str) -> String {
    let t: String = name
        .trim()
        .trim_end_matches(".png")
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let t = t.trim_matches([' ', '.']);
    if t.is_empty() { NAME } else { t }.to_owned()
}

/// The number after the highest one `name` has among these files.
pub fn next_number<'a>(name: &str, files: impl Iterator<Item = &'a str>) -> u32 {
    let start = format!("{name}_").to_lowercase();
    files
        .filter_map(|f| {
            let f = f.to_lowercase();
            f.strip_prefix(&start)?.strip_suffix(".png")?.parse().ok()
        })
        .max()
        .map_or(1, |n: u32| n.saturating_add(1))
}

/// `Pictures/Prism` in the user's folder.
#[cfg(not(target_arch = "wasm32"))]
pub fn usual_folder() -> String {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(std::path::PathBuf::from)
        .unwrap_or_default()
        .join("Pictures")
        .join("Prism")
        .display()
        .to_string()
}

#[cfg(target_arch = "wasm32")]
pub fn usual_folder() -> String {
    "Downloads".into()
}

/// The file the next picture goes to.
#[cfg(not(target_arch = "wasm32"))]
pub fn next_file(folder: &str, name: &str) -> String {
    let names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    let n = next_number(name, names.iter().map(String::as_str));
    format!("{name}_{n:03}.png")
}

/// The browser does not say what is in Downloads: numbers count up from
/// when the page opened.
#[cfg(target_arch = "wasm32")]
pub fn next_file(_folder: &str, name: &str) -> String {
    let made = MADE.with_borrow(Clone::clone);
    let n = next_number(name, made.iter().map(String::as_str));
    format!("{name}_{n:03}.png")
}

#[cfg(target_arch = "wasm32")]
thread_local! {
    static MADE: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Save it under the next free number; never over another file.
#[cfg(not(target_arch = "wasm32"))]
fn save(folder: &str, name: &str, png: &[u8]) -> Result<String, String> {
    use std::io::Write;
    let why = |e: std::io::Error| format!("{folder}: {e}");
    std::fs::create_dir_all(folder).map_err(why)?;
    loop {
        let to = std::path::Path::new(folder).join(next_file(folder, name));
        match std::fs::File::create_new(&to) {
            Ok(mut f) => {
                f.write_all(png).map_err(why)?;
                return Ok(to.display().to_string());
            }
            // Another program took the name just now.
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(why(e)),
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn save(folder: &str, name: &str, png: &[u8]) -> Result<String, String> {
    let file = next_file(folder, name);
    crate::mesh_files::save(&file, "png", png)?;
    MADE.with_borrow_mut(|m| m.push(file.clone()));
    Ok(file)
}

/// Why a picture of this size cannot be made here, if it cannot.
fn too_big(limits: &wgpu::Limits, [w, h]: [u32; 2]) -> Option<String> {
    let side = limits.max_texture_dimension_2d;
    if w.max(h) > side {
        return Some(format!("This GPU renders at most {side} pixels a side."));
    }
    let most = Tracer::most_pixels(limits);
    let n = u64::from(w) * u64::from(h);
    (n > most).then(|| {
        let fits = (f64::from(w.max(h)) * (most as f64 / n as f64).sqrt()) as u32;
        format!("Too big for this GPU: at most about {fits} pixels on the longer side.")
    })
}

impl Final {
    pub fn start(
        device: &wgpu::Device,
        gpu: &wgpu::AdapterInfo,
        ctx: &egui::Context,
        raw: Raw,
        order: Order,
    ) -> Result<Final, String> {
        if let Some(why) = crate::render_live::cannot(device, gpu) {
            return Err(why);
        }
        if let Some(why) = too_big(&device.limits(), order.size) {
            return Err(why);
        }
        Ok(Final {
            building: Some(build(raw, ctx)),
            order,
            tracer: Tracer::new(device),
            room: None,
            started: None,
            last: None,
            reading: None,
            writing: None,
            finish: false,
        })
    }

    /// One frame's worth.
    pub fn frame(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Step {
        let now = Instant::now();
        let o = &self.order;
        let time = self
            .started
            .map_or(0.0, |t| now.duration_since(t).as_secs_f64());
        let going = |samples, saving| {
            Step::Going(Standing {
                samples,
                of: o.samples,
                time,
                limit: o.limit,
                saving,
            })
        };
        if let Some(w) = &self.writing {
            return match w.try_recv() {
                Ok(r) => Step::Done(r),
                Err(_) => going(self.tracer.samples(), true),
            };
        }
        if let Some(r) = &self.reading {
            let Some(done) = r.poll(device) else {
                return going(self.tracer.samples(), true);
            };
            let Some(picture) = done else {
                return Step::Done(Err("The GPU did not give the picture back.".into()));
            };
            let (tx, rx) = std::sync::mpsc::channel();
            let (folder, name) = (o.folder.clone(), o.name.clone());
            let work = move || {
                let _ = tx.send(save(&folder, &name, &picture.png()));
            };
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::spawn(work);
            #[cfg(target_arch = "wasm32")]
            work();
            self.writing = Some(rx);
            return going(self.tracer.samples(), true);
        }
        if let Some(b) = &self.building {
            let Ok(scene) = b.try_recv() else {
                return going(0, false);
            };
            self.building = None;
            if let Err(why) = self.tracer.set_scene(device, &scene) {
                return Step::Done(Err(why));
            }
            // A big picture may be more than the GPU's memory holds.
            let scope = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
            self.tracer.set(&o.settings);
            self.tracer.aim(
                device,
                queue,
                o.size,
                &o.camera,
                o.lens,
                &o.style,
                &o.lighting,
            );
            self.tracer.reserve(device);
            self.room = Some(answer(scope.pop()));
        }
        if let Some(r) = &self.room {
            match r.try_recv() {
                Ok(None) => self.room = None,
                Ok(Some(why)) => {
                    log::warn!("render: {why}");
                    return Step::Done(Err(
                        "The GPU has too little memory for a picture this big.".into(),
                    ));
                }
                Err(_) => return going(0, false),
            }
        }
        self.started.get_or_insert(now);
        if let Some(last) = self.last.replace(now) {
            self.tracer.pace(now.duration_since(last).as_secs_f64());
        }
        // At the limit it ends with the samples it has: one at least.
        let done = self.tracer.samples();
        let over = self.finish || o.limit.is_some_and(|l| time >= l);
        let most = if over && done > 0 { done } else { o.samples };
        let mut enc = device.create_command_encoder(&Default::default());
        if !self.tracer.step(device, queue, &mut enc, most)
            && let Some(t) = self.tracer.texture()
        {
            self.reading = Some(start_read(device, &mut enc, t));
        }
        queue.submit([enc.finish()]);
        going(self.tracer.samples(), self.reading.is_some())
    }
}

/// Wait for the GPU's word on whether something went wrong.
fn answer(
    word: impl Future<Output = Option<wgpu::Error>> + wgpu::WasmNotSend + 'static,
) -> Receiver<Option<String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let work = async move {
        let _ = tx.send(word.await.map(|e| e.to_string()));
    };
    #[cfg(not(target_arch = "wasm32"))]
    pollster::block_on(work);
    #[cfg(target_arch = "wasm32")]
    wasm_bindgen_futures::spawn_local(work);
    rx
}

/// A time limit as typed: minutes (`5`, `1.5`) or `m:ss`. Nothing: none.
pub fn minutes(text: &str) -> Option<f32> {
    let t = text.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    let m = match t.split_once(':') {
        Some((m, s)) => m.trim().parse::<f32>().ok()? + s.trim().parse::<f32>().ok()? / 60.0,
        None => t.parse().ok()?,
    };
    (m.is_finite() && m >= 0.0).then_some(m)
}

/// Seconds as `m:ss`.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_names_and_times() {
        assert_eq!(size_of(1920, [1600, 900]), [1920, 1080]);
        assert_eq!(size_of(1000, [300, 600]), [500, 1000]);
        assert_eq!(size_of(16, [5000, 1]), [16, 1]);
        for (typed, name) in [
            (" Boat.png ", "Boat"),
            ("a/b:c", "a_b_c"),
            ("..", NAME),
            ("", NAME),
        ] {
            assert_eq!(clean(typed), name);
        }
        let files = ["boat_001.png", "Boat_007.png", "Boat_x.png", "Boats_9.png"];
        assert_eq!(next_number("Boat", files.into_iter()), 8);
        assert_eq!(next_number("Car", files.into_iter()), 1);
        assert_eq!(minutes("1:30"), Some(1.5));
        assert_eq!((minutes(""), minutes("2")), (Some(0.0), Some(2.0)));
        assert_eq!((minutes("-1"), minutes("x")), (None, None));
        assert_eq!(clock(75.9), "1:15");
    }

    /// Each picture gets the next number, and none is written over.
    #[test]
    fn pictures_number_themselves() {
        let dir = std::env::temp_dir().join(format!("prism-render-{}", std::process::id()));
        let folder = dir.display().to_string();
        for n in 1..4u8 {
            let to = save(&folder, NAME, &[n]).expect("saved");
            assert!(to.ends_with(&format!("Renderpic_00{n}.png")), "{to}");
            assert_eq!(std::fs::read(to).expect("there"), [n]);
        }
        assert!(
            save(&folder, "Boat", &[9])
                .expect("saved")
                .ends_with("Boat_001.png")
        );
        std::fs::remove_dir_all(dir).expect("ours");
    }

    #[test]
    fn a_picture_too_big_says_what_fits() {
        let limits = wgpu::Limits {
            max_texture_dimension_2d: 16384,
            max_storage_buffer_binding_size: 128 << 20,
            max_buffer_size: 1 << 30,
            ..Default::default()
        };
        assert_eq!(too_big(&limits, [3840, 2160]), None);
        assert!(too_big(&limits, [7680, 4320]).is_some_and(|w| w.contains("3861")));
        assert!(too_big(&limits, [20000, 10]).is_some());
    }
}
