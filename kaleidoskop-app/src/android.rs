//! Android-Einstieg: NativeActivity startet `android_main`. Die Glasteile liegen in den
//! App-Assets, die Einstellungen im privaten Datenordner der App.

use std::io::Read;
use std::sync::OnceLock;

use egui_winit::winit::platform::android::activity::{AndroidApp, WindowManagerFlags};
use egui_winit::winit::event_loop::EventLoop;
use egui_winit::winit::platform::android::EventLoopBuilderExtAndroid;

use crate::pieces::Library;

static APP: OnceLock<AndroidApp> = OnceLock::new();

/// Die laufende Android-App (für Berechtigungen und Assets)
pub fn app() -> Option<&'static AndroidApp> {
    APP.get()
}

fn read_asset(app: &AndroidApp, name: &str) -> Result<Vec<u8>, String> {
    let name = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
    let mut asset = app.asset_manager().open(&name).ok_or_else(|| format!("Asset {name:?} fehlt"))?;
    let mut buf = Vec::new();
    asset.read_to_end(&mut buf).map_err(|e| e.to_string())?;
    Ok(buf)
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    android_logger::init_once(android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("Kaleidoskop"));
    std::panic::set_hook(Box::new(|info| log::error!("Absturz: {info}")));

    if let Some(dir) = app.internal_data_path() {
        crate::settings::set_dir(dir);
    }
    // Bildschirm bleibt an, solange das Kaleidoskop läuft; Vollbild ohne Statusleiste
    app.set_window_flags(WindowManagerFlags::KEEP_SCREEN_ON | WindowManagerFlags::FULLSCREEN, WindowManagerFlags::empty());

    let json = read_asset(&app, "pieces.json").expect("Glasteile");
    let bin = read_asset(&app, "pieces.bin").expect("Glasteile");
    let lib = Library::from_bytes(&String::from_utf8_lossy(&json), &bin).expect("Glasteile");
    log::info!("{} Glasteile geladen", lib.variants.len());

    let _ = APP.set(app.clone());
    let event_loop = EventLoop::builder().with_android_app(app).build().expect("Ereignisschleife");
    crate::app::run(event_loop, false, lib);
}

/// Mikrofon-Erlaubnis prüfen und, falls nötig, einmal nachfragen. Gibt zurück, ob sie erteilt ist.
pub fn ensure_record_permission() -> bool {
    use jni::objects::{JObject, JValue};
    let Some(app) = app() else { return false };
    let result = (|| -> jni::errors::Result<bool> {
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _)? };
        let mut env = vm.attach_current_thread()?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        let perm = env.new_string("android.permission.RECORD_AUDIO")?;
        let granted = env
            .call_method(&activity, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&perm)])?
            .i()?;
        if granted == 0 {
            return Ok(true);
        }
        static ASKED: OnceLock<()> = OnceLock::new();
        if ASKED.set(()).is_ok() {
            let arr = env.new_object_array(1, "java/lang/String", &perm)?;
            env.call_method(&activity, "requestPermissions", "([Ljava/lang/String;I)V", &[JValue::Object(&arr), JValue::Int(1)])?;
        }
        Ok(false)
    })();
    result.unwrap_or_else(|e| {
        log::warn!("Mikrofon-Erlaubnis: {e}");
        false
    })
}

/// Bewegungssensoren: Schwerkraft (wo „oben“ ist, in Gerätekoordinaten, m/s²: x rechts, y oben, z aus dem
/// Bildschirm) und Schütteln (mehrere kräftige Stöße kurz hintereinander).
/// Läuft in einem eigenen Faden mit eigenem Looper, damit die Ereignisschleife der App unberührt bleibt.
pub struct Tilt {
    up: std::sync::Arc<std::sync::Mutex<[f32; 3]>>,
    shakes: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// Einzelne Stöße: Zähler und Beschleunigung (ohne Schwerkraft) des letzten Stoßes
    jolts: std::sync::Arc<std::sync::atomic::AtomicU32>,
    jolt: std::sync::Arc<std::sync::Mutex<[f32; 3]>>,
    seen_jolt: u32,
    /// Schwelle für einen Stoß in m/s² (als f32-Bits)
    threshold: std::sync::Arc<std::sync::atomic::AtomicU32>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    seen: u32,
}

impl Tilt {
    pub fn new() -> Option<Tilt> {
        use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
        use std::sync::{mpsc, Arc, Mutex};
        let up = Arc::new(Mutex::new([0.0, 9.81, 0.0]));
        let shakes = Arc::new(AtomicU32::new(0));
        let jolts = Arc::new(AtomicU32::new(0));
        let jolt = Arc::new(Mutex::new([0.0f32; 3]));
        let (jolts2, jolt2) = (jolts.clone(), jolt.clone());
        let threshold = Arc::new(AtomicU32::new(14.0f32.to_bits()));
        let stop = Arc::new(AtomicBool::new(false));
        let (ok_tx, ok_rx) = mpsc::channel();
        let (up2, shakes2, thr2, stop2) = (up.clone(), shakes.clone(), threshold.clone(), stop.clone());
        std::thread::spawn(move || unsafe {
            // Paketname der App; Forks setzen beim Bauen einen eigenen (KALEIDOSKOP_PACKAGE, siehe build-apk.sh)
            let pkg = std::ffi::CString::new(option_env!("KALEIDOSKOP_PACKAGE").unwrap_or("de.kaleidoskop.app")).unwrap_or_default();
            let mgr = ndk_sys::ASensorManager_getInstanceForPackage(pkg.as_ptr());
            if mgr.is_null() {
                let _ = ok_tx.send(false);
                return;
            }
            const GRAVITY: i32 = ndk_sys::ASENSOR_TYPE_GRAVITY as i32;
            const ACCEL: i32 = ndk_sys::ASENSOR_TYPE_ACCELEROMETER as i32;
            // Schwerkraftsensor für ruhiges Neigen, Beschleunigungssensor fürs Schütteln
            // (fehlt der Schwerkraftsensor, wird sie aus der Beschleunigung herausgefiltert)
            let grav = ndk_sys::ASensorManager_getDefaultSensor(mgr, GRAVITY);
            let accel = ndk_sys::ASensorManager_getDefaultSensor(mgr, ACCEL);
            if grav.is_null() && accel.is_null() {
                let _ = ok_tx.send(false);
                return;
            }
            let looper = ndk_sys::ALooper_prepare(ndk_sys::ALOOPER_PREPARE_ALLOW_NON_CALLBACKS as i32);
            let queue = ndk_sys::ASensorManager_createEventQueue(mgr, looper, 1, None, std::ptr::null_mut());
            if queue.is_null() {
                let _ = ok_tx.send(false);
                return;
            }
            for sensor in [grav, accel] {
                if !sensor.is_null() {
                    ndk_sys::ASensorEventQueue_enableSensor(queue, sensor);
                    ndk_sys::ASensorEventQueue_setEventRate(queue, sensor, 20_000);
                }
            }
            let _ = ok_tx.send(true);
            let mut g_est = [0.0f32, 9.81, 0.0];
            let mut peaks: std::collections::VecDeque<f64> = Default::default();
            let mut last_peak = -1.0f64;
            let mut last_shake = -10.0f64;
            let mut last_jolt = -1.0f64;
            let mut ev: [ndk_sys::ASensorEvent; 16] = std::mem::zeroed();
            while !stop2.load(Ordering::Relaxed) {
                ndk_sys::ALooper_pollOnce(100, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
                loop {
                    let n = ndk_sys::ASensorEventQueue_getEvents(queue, ev.as_mut_ptr(), ev.len());
                    if n <= 0 {
                        break;
                    }
                    for e in &ev[..n as usize] {
                        let d = e.__bindgen_anon_1.__bindgen_anon_1.data;
                        let v = [d[0], d[1], d[2]];
                        if e.type_ == GRAVITY {
                            g_est = v;
                            *up2.lock().unwrap() = v;
                        } else if e.type_ == ACCEL {
                            if grav.is_null() {
                                for i in 0..3 {
                                    g_est[i] += (v[i] - g_est[i]) * 0.1;
                                }
                                *up2.lock().unwrap() = g_est;
                            }
                            // Stoß: Beschleunigung ohne Schwerkraft über der Schwelle
                            let lin = ((v[0] - g_est[0]).powi(2) + (v[1] - g_est[1]).powi(2) + (v[2] - g_est[2]).powi(2)).sqrt();
                            let t = e.timestamp as f64 * 1e-9;
                            let thr = f32::from_bits(thr2.load(Ordering::Relaxed));
                            // Einzelner Ruck: schon bei 60 % der Schüttelschwelle, höchstens 8 je Sekunde
                            if lin > thr * 0.6 && t - last_jolt > 0.12 {
                                last_jolt = t;
                                *jolt2.lock().unwrap() = [v[0] - g_est[0], v[1] - g_est[1], v[2] - g_est[2]];
                                jolts2.fetch_add(1, Ordering::Relaxed);
                            }
                            if lin > thr && t - last_peak > 0.1 {
                                last_peak = t;
                                peaks.push_back(t);
                            }
                            while peaks.front().is_some_and(|p| t - p > 1.0) {
                                peaks.pop_front();
                            }
                            // Drei Stöße innerhalb einer Sekunde = Schütteln
                            if peaks.len() >= 3 && t - last_shake > 2.0 {
                                last_shake = t;
                                peaks.clear();
                                shakes2.fetch_add(1, Ordering::Relaxed);
                                log::info!("Geschüttelt");
                            }
                        }
                    }
                }
            }
            for sensor in [grav, accel] {
                if !sensor.is_null() {
                    ndk_sys::ASensorEventQueue_disableSensor(queue, sensor);
                }
            }
            ndk_sys::ASensorManager_destroyEventQueue(mgr, queue);
        });
        if ok_rx.recv().unwrap_or(false) {
            log::info!("Bewegungssensoren aktiv");
            Some(Tilt { up, shakes, jolts, jolt, seen_jolt: 0, threshold, stop, seen: 0 })
        } else {
            log::warn!("Keine Bewegungssensoren");
            None
        }
    }

    /// Neueste Schwerkraftmessung
    pub fn read(&mut self) -> [f32; 3] {
        *self.up.lock().unwrap()
    }

    /// Letzter Ruck seit dem letzten Aufruf: Beschleunigung in m/s² (Gerätekoordinaten)
    pub fn jolted(&mut self) -> Option<[f32; 3]> {
        use std::sync::atomic::Ordering;
        let n = self.jolts.load(Ordering::Relaxed);
        if n == self.seen_jolt {
            return None;
        }
        self.seen_jolt = n;
        Some(*self.jolt.lock().unwrap())
    }

    /// Wurde seit dem letzten Aufruf geschüttelt? `sens` 0..1: je höher, desto leichter
    pub fn shaken(&mut self, sens: f32) -> bool {
        use std::sync::atomic::Ordering;
        // Schwelle zwischen 25 m/s² (kräftig schütteln) und 8 m/s² (leicht)
        self.threshold.store((25.0 - 17.0 * sens.clamp(0.0, 1.0)).to_bits(), Ordering::Relaxed);
        let n = self.shakes.load(Ordering::Relaxed);
        let new = n != self.seen;
        self.seen = n;
        new
    }
}

impl Drop for Tilt {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Bildschirmdrehung: 0 = hochkant, 1 = 90°, 2 = 180°, 3 = 270°
pub fn display_rotation() -> i32 {
    use jni::objects::JObject;
    let Some(app) = app() else { return 0 };
    (|| -> jni::errors::Result<i32> {
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _)? };
        let mut env = vm.attach_current_thread()?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        let wm = env.call_method(&activity, "getWindowManager", "()Landroid/view/WindowManager;", &[])?.l()?;
        let display = env.call_method(&wm, "getDefaultDisplay", "()Landroid/view/Display;", &[])?.l()?;
        env.call_method(&display, "getRotation", "()I", &[])?.i()
    })()
    .unwrap_or(0)
}

/// Gerätekoordinaten in Bildschirmkoordinaten (x rechts, y oben) umrechnen
pub fn to_screen(v: [f32; 3], rotation: i32) -> [f32; 3] {
    match rotation & 3 {
        1 => [-v[1], v[0], v[2]],
        2 => [-v[0], -v[1], v[2]],
        3 => [v[1], -v[0], v[2]],
        _ => v,
    }
}

/// App in den Hintergrund schicken, wie die Zurück-Taste es bei Android-Apps tut
pub fn move_to_back() {
    use jni::objects::JObject;
    let Some(app) = app() else { return };
    let _ = (|| -> jni::errors::Result<()> {
        let vm = unsafe { jni::JavaVM::from_raw(app.vm_as_ptr() as *mut _)? };
        let mut env = vm.attach_current_thread()?;
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jni::sys::jobject) };
        env.call_method(&activity, "moveTaskToBack", "(Z)Z", &[true.into()])?;
        Ok(())
    })();
}
