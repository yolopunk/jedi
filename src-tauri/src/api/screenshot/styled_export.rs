//! Run alone with Xvfb on Linux or a hidden WebView2 on Windows.
use super::*;

/// The clipboard belongs to the window station. A non-interactive station keeps the
/// copy step below away from the clipboard of the signed-in desktop.
#[cfg(windows)]
mod private_desktop {
  use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
  };
  use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
  use windows_sys::Win32::System::StationsAndDesktops::{
    CreateDesktopW, CreateWindowStationW, GetProcessWindowStation, GetUserObjectInformationW,
    SetProcessWindowStation, DESKTOP_CREATEMENU, DESKTOP_CREATEWINDOW, DESKTOP_DELETE,
    DESKTOP_ENUMERATE, DESKTOP_HOOKCONTROL, DESKTOP_JOURNALPLAYBACK, DESKTOP_JOURNALRECORD,
    DESKTOP_READOBJECTS, DESKTOP_READ_CONTROL, DESKTOP_SWITCHDESKTOP, DESKTOP_WRITEOBJECTS,
    DESKTOP_WRITE_DAC, DESKTOP_WRITE_OWNER, UOI_NAME,
  };
  use windows_sys::Win32::UI::WindowsAndMessaging::WINSTA_ALL_ACCESS;

  pub(super) const INTERACTIVE: &str = "WinSta0";
  // CF_UNICODETEXT is gated behind Win32_System_Ole, which the crate does not enable.
  const CF_UNICODETEXT: u32 = 13;
  // windows-sys 0.59 does not export the combined mask.
  const DESKTOP_ALL_ACCESS: u32 = DESKTOP_CREATEMENU
    | DESKTOP_CREATEWINDOW
    | DESKTOP_DELETE
    | DESKTOP_ENUMERATE
    | DESKTOP_HOOKCONTROL
    | DESKTOP_JOURNALPLAYBACK
    | DESKTOP_JOURNALRECORD
    | DESKTOP_READ_CONTROL
    | DESKTOP_READOBJECTS
    | DESKTOP_SWITCHDESKTOP
    | DESKTOP_WRITEOBJECTS
    | DESKTOP_WRITE_DAC
    | DESKTOP_WRITE_OWNER;

  pub(super) fn station_name() -> String {
    // SAFETY: The handle is valid for the process lifetime.
    let station = unsafe { GetProcessWindowStation() };
    name_of(station)
  }

  fn name_of(station: windows_sys::Win32::System::StationsAndDesktops::HWINSTA) -> String {
    let mut buffer = [0u16; 64];
    let mut needed = 0;
    // SAFETY: The buffer is sized to the length passed in and outlives the call.
    let read = unsafe {
      GetUserObjectInformationW(
        station,
        UOI_NAME,
        buffer.as_mut_ptr().cast(),
        std::mem::size_of_val(&buffer) as u32,
        &mut needed,
      )
    };
    assert_ne!(read, 0, "GetUserObjectInformationW failed");
    let characters = (needed as usize / 2).saturating_sub(1);
    String::from_utf16_lossy(&buffer[..characters.min(buffer.len() - 1)])
  }

  /// Creates an unnamed non-interactive window station with a Default desktop and
  /// returns its name. The caller is switched back to its own station. The handles
  /// stay open until exit, so the station outlives the runner.
  pub(super) fn create() -> String {
    // SAFETY: No security attributes. Handles are never closed on purpose.
    unsafe {
      let previous = GetProcessWindowStation();
      let previous_name = name_of(previous);
      let station = CreateWindowStationW(
        std::ptr::null(),
        0,
        WINSTA_ALL_ACCESS as u32,
        std::ptr::null(),
      );
      assert!(
        !station.is_null(),
        "CreateWindowStationW failed: {}",
        std::io::Error::last_os_error()
      );
      assert_ne!(
        SetProcessWindowStation(station),
        0,
        "SetProcessWindowStation failed: {}",
        std::io::Error::last_os_error()
      );
      // A fresh station has no desktop yet. CreateProcess needs one to connect to.
      let desktop = CreateDesktopW(
        windows_sys::w!("Default"),
        std::ptr::null(),
        std::ptr::null(),
        0,
        DESKTOP_ALL_ACCESS,
        std::ptr::null(),
      );
      let restored = SetProcessWindowStation(previous);
      assert!(
        !desktop.is_null(),
        "Default desktop unavailable: {}",
        std::io::Error::last_os_error()
      );
      assert_ne!(
        restored,
        0,
        "SetProcessWindowStation back failed: {}",
        std::io::Error::last_os_error()
      );
      assert_eq!(station_name(), previous_name);
      name_of(station)
    }
  }

  /// Runs a command line on the station's Default desktop and returns its exit code.
  /// Children of that process connect to the same station, WebView2 included.
  pub(super) fn run_on(station: &str, command_line: &str) -> i32 {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
      CreateProcessW, GetExitCodeProcess, WaitForSingleObject, INFINITE, PROCESS_INFORMATION,
      STARTUPINFOW,
    };
    let desktop: Vec<u16> = format!("{station}\\Default\0").encode_utf16().collect();
    let mut command_line: Vec<u16> = format!("{command_line}\0").encode_utf16().collect();
    let mut startup: STARTUPINFOW = unsafe { std::mem::zeroed() };
    startup.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
    startup.lpDesktop = desktop.as_ptr().cast_mut();
    let mut process: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: Every pointer refers to a live buffer for the duration of the call.
    let created = unsafe {
      CreateProcessW(
        std::ptr::null(),
        command_line.as_mut_ptr(),
        std::ptr::null(),
        std::ptr::null(),
        1,
        0,
        std::ptr::null(),
        std::ptr::null(),
        &startup,
        &mut process,
      )
    };
    assert_ne!(
      created,
      0,
      "CreateProcessW onto {station} failed: {}",
      std::io::Error::last_os_error()
    );
    // SAFETY: Both handles come from CreateProcessW above.
    unsafe {
      WaitForSingleObject(process.hProcess, INFINITE);
      let mut code = 0;
      GetExitCodeProcess(process.hProcess, &mut code);
      CloseHandle(process.hThread);
      CloseHandle(process.hProcess);
      code as i32
    }
  }

  pub(super) fn sequence() -> u32 {
    // SAFETY: No preconditions.
    unsafe { GetClipboardSequenceNumber() }
  }

  /// Reads CF_UNICODETEXT through Win32 rather than the plugin that wrote it.
  pub(super) fn clipboard_text() -> Option<String> {
    // SAFETY: The memory handle is only read while the clipboard is open.
    unsafe {
      if OpenClipboard(std::ptr::null_mut()) == 0 {
        return None;
      }
      let handle = GetClipboardData(CF_UNICODETEXT);
      let text = if handle.is_null() {
        None
      } else {
        let units = GlobalLock(handle) as *const u16;
        let mut length = 0;
        if !units.is_null() {
          while *units.add(length) != 0 {
            length += 1;
          }
        }
        let text = (!units.is_null())
          .then(|| String::from_utf16_lossy(std::slice::from_raw_parts(units, length)));
        GlobalUnlock(handle);
        text
      };
      CloseClipboard();
      text
    }
  }
}

#[cfg(windows)]
pub(super) struct PrivateGallery(pub(super) PathBuf);

#[cfg(target_os = "linux")]
fn isolated_home() -> PathBuf {
  // Never enable clipboard commands on a physical display or a Wayland bridge.
  let display = std::env::var("DISPLAY").unwrap();
  let number: u32 = display.strip_prefix(':').unwrap().parse().unwrap();
  assert!(number >= 99);
  assert!(std::env::var_os("WAYLAND_DISPLAY").is_none());
  assert_eq!(std::env::var("GDK_BACKEND").as_deref(), Ok("x11"));
  assert!(std::env::var("XAUTHORITY").unwrap().contains("xvfb-run."));
  let pid: u32 = fs::read_to_string(format!("/tmp/.X{number}-lock"))
    .unwrap()
    .trim()
    .parse()
    .unwrap();
  assert!(fs::read_link(format!("/proc/{pid}/exe"))
    .unwrap()
    .ends_with("Xvfb"));
  assert!(fs::read(format!("/proc/{pid}/cmdline"))
    .unwrap()
    .split(|&b| b == 0)
    .any(|arg| arg == display.as_bytes()));
  let home = std::env::current_dir().unwrap();
  assert_eq!(home.parent(), Some(std::path::Path::new("/tmp")));
  assert!(home
    .file_name()
    .unwrap()
    .to_string_lossy()
    .starts_with("jedi-styled."));
  assert_eq!(std::env::var_os("HOME").unwrap(), home.as_os_str());
  assert_eq!(
    std::env::var_os("XDG_DATA_HOME").unwrap(),
    home.join("data").as_os_str()
  );
  home
}

#[test]
#[ignore = "Requires custom-protocol assets and a standalone native event loop"]
fn styled_export_round_trip() {
  run_gallery(false);
}

#[test]
#[ignore = "Requires custom-protocol assets, OCR models and a standalone event loop"]
fn ocr_review_round_trip() {
  // Cargo runs tests from deps/, while Tauri resolves models relative to the
  // packaged executable. Recreate that layout without changing the OCR resolver.
  let exe = std::env::current_exe().unwrap();
  let deps = exe.parent().unwrap();
  if deps.ends_with("deps") {
    let bundle = tempfile::tempdir_in(deps).unwrap();
    let bin = bundle.path().join("bin");
    fs::create_dir(&bin).unwrap();
    let runner = bin.join(exe.file_name().unwrap());
    fs::hard_link(&exe, &runner)
      .or_else(|_| fs::copy(&exe, &runner).map(|_| ()))
      .unwrap();
    #[cfg(windows)]
    let models = bin.join("ocr");
    #[cfg(target_os = "linux")]
    let models = bundle.path().join("lib/Jedi/ocr");
    fs::create_dir_all(&models).unwrap();
    for name in ["det.rten", "rec.rten", "dict.txt"] {
      fs::copy(
        deps.parent().unwrap().join("ocr").join(name),
        models.join(name),
      )
      .unwrap();
    }
    #[cfg(windows)]
    let code = {
      let station = private_desktop::create();
      println!("Window station {station}");
      // The parent stays on the interactive station. Its clipboard sequence number
      // must not move while the runner copies; another program writing to the
      // clipboard during the run would trip this as well.
      let sequence = private_desktop::sequence();
      let code = private_desktop::run_on(
        &station,
        &format!(
          "\"{}\" ocr_review_round_trip --ignored --nocapture",
          runner.display()
        ),
      );
      assert_eq!(
        sequence,
        private_desktop::sequence(),
        "the interactive clipboard changed while the isolated window ran"
      );
      code
    };
    #[cfg(not(windows))]
    let code = {
      let status = std::process::Command::new(runner)
        .args(["ocr_review_round_trip", "--ignored", "--nocapture"])
        .status()
        .unwrap();
      status.code().unwrap_or(1)
    };
    assert_eq!(code, 0, "OCR window failed with exit code {code}");
    return;
  }
  run_gallery(true);
}

fn run_gallery(ocr: bool) {
  #[cfg(target_os = "linux")]
  let home = isolated_home();
  #[cfg(windows)]
  let profile = tempfile::tempdir().unwrap();
  #[cfg(windows)]
  let home = profile.path().to_owned();
  #[cfg(windows)]
  if ocr {
    // Copying must never reach the clipboard of the signed-in desktop.
    assert_ne!(
      private_desktop::station_name(),
      private_desktop::INTERACTIVE,
      "start from the deps/ layout so the runner gets a private window station"
    );
  }
  let builder = tauri::Builder::default()
    .any_thread()
    .plugin(tauri_plugin_clipboard_manager::init());
  let app = builder
    .invoke_handler(tauri::generate_handler![
      super::list_screenshots,
      crate::api::screenshot_ocr::screenshot_ocr,
      crate::api::screenshot_ocr::screenshot_copy_text,
      super::read_image_data_url,
      super::screenshot_save_styled
    ])
    .setup(move |app| {
      #[cfg(target_os = "linux")]
      assert_eq!(app.path().picture_dir()?, home.join("Pictures"));
      #[cfg(windows)]
      {
        // Windows known folders ignore HOME. Isolate both gallery lookups before IPC.
        let gallery = home.join("gallery");
        fs::create_dir(&gallery)?;
        assert!(app.manage(PrivateGallery(gallery)));
      }
      let dir = screenshots_dir(app.handle())?;
      assert_eq!(dir.read_dir()?.count(), 0);
      let source = dir.join("Jedi_fixture.png");
      image::RgbaImage::from_pixel(320, 180, image::Rgba([12u8, 170, 58, 255])).save(&source)?;
      let original = fs::read(&source)?;
      if ocr {
        fs::write(
          dir.join("Jedi_text.png"),
          include_bytes!("../../../tests/fixtures/ocr-english.png"),
        )?;
        #[cfg(windows)]
        app
          .asset_protocol_scope()
          .allow_file(dir.join("Jedi_text.png"))?;
        println!(
          "Model directory {:?}",
          app.path().resource_dir()?.join("ocr")
        );
      }
      let (tx, rx) = std::sync::mpsc::channel();
      let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("screenshot".into()))
        .inner_size(1200., 768.)
        .visible(!cfg!(windows))
        .data_directory(home.join("webview"))
        .on_document_title_changed(move |_, title| {
          let _ = tx.send(title);
        })
        .build()?;
      std::thread::spawn(move || {
        let mut passed = false;
        let mut last = String::new();
        // The step script re-announces the title on every poll, so the event can
        // arrive more than once before step 9 lands.
        let mut copy_checked = false;
        for _ in 0..160 {
          std::thread::sleep(Duration::from_millis(160));
          let script = if ocr {
            format!("window.checkCopy=true;{OCR_STEP}")
          } else {
            STEP.to_owned()
          };
          if window.eval(script).is_err() {
            break;
          }
          if let Ok(title) = rx.recv_timeout(Duration::from_millis(120)) {
            last = title;
          }
          if ocr {
            if last == "ocr-read-copy" && !copy_checked {
              copy_checked = true;
              let expected = "JEDI corrected 54321";
              #[cfg(target_os = "linux")]
              {
                let (send, received) = std::sync::mpsc::channel();
                window
                  .run_on_main_thread(move || {
                    gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD).request_text(
                      move |_, text| {
                        let _ = send.send(text == Some(expected));
                      },
                    );
                  })
                  .unwrap();
                if received.recv_timeout(Duration::from_secs(3)) != Ok(true) {
                  eprintln!("Xvfb clipboard mismatch");
                  break;
                }
                println!("PASS GTK read back corrected OCR text");
              }
              #[cfg(windows)]
              {
                if private_desktop::clipboard_text().as_deref() != Some(expected) {
                  eprintln!("Win32 clipboard mismatch");
                  break;
                }
                println!(
                  "PASS Win32 read back corrected OCR text in {}",
                  private_desktop::station_name()
                );
              }
              window.eval("window.ocrStep = 9").unwrap();
              last.clear();
            }
            if last == "ocr-ok" || last.starts_with("ocr-error") {
              passed = last == "ocr-ok"
                && fs::read(&source).unwrap() == original
                && dir.read_dir().unwrap().count() == 2;
              break;
            }
          } else if last == "3|2|false" {
            let copy = dir
              .read_dir()
              .unwrap()
              .flatten()
              .map(|e| e.path())
              .find(|p| p != &source);
            if let Some(path) = copy {
              let img = image::open(path).unwrap().to_rgba8();
              passed = img.dimensions() == (448, 308)
                && img.get_pixel(224, 154).0 == [12, 170, 58, 255]
                && fs::read(&source).unwrap() == original;
              println!(
                "Export {:?}, center {:?}, preserved source and gallery: {passed}",
                img.dimensions(),
                img.get_pixel(224, 154)
              );
            }
            break;
          }
        }
        println!("Last gallery state {last}");
        let code = i32::from(!passed);
        window.app_handle().exit(code);
        // On a non-interactive window station the loop does not return after the
        // exit request and the browser process stays alive. The result above is
        // final, so leave rather than wait on it.
        #[cfg(windows)]
        {
          std::thread::sleep(Duration::from_secs(10));
          eprintln!("WebView2 did not close on the private station; exiting with {code}");
          std::process::exit(code);
        }
      });
      Ok(())
    })
    .build(tauri::generate_context!())
    .unwrap();
  let code = app.run_return(|_, _| {});
  println!("Loop returned {code}");
  assert_eq!(code, 0);
}

const STEP: &str = r#"(() => {
  const find = s => document.querySelector(s)
  const count = document.querySelectorAll('.capture-card').length
  if (!window.exportStep && count === 1) {
    find('.capture-open').click()
    window.exportStep = 1
  } else if (window.exportStep === 1 && find('.mode-btn')) {
    document.querySelectorAll('.mode-btn')[2].click()
    window.exportStep = 2
  } else if (window.exportStep === 2 && find('.export-panel button:enabled') && find('.canvas-viewport canvas')) {
    find('.export-panel button').click()
    window.exportStep = 3
  }
  document.title = [window.exportStep, count, !!find('.quicklook')].join('|')
})()"#;

const OCR_STEP: &str = r#"(() => {
  const find = s => document.querySelector(s)
  const toggle = find('.ql-topbar .outline[aria-pressed]')
  const field = find('.ocr-panel textarea')
  const failure = find('.ocr-panel [role=alert]')
  const step = window.ocrStep || 0
  document.title = 'ocr-' + step
  if (failure) {
    document.title = 'ocr-error ' + failure.innerText
  } else if (step === 0 && find('.capture-open[aria-label="Jedi_text.png"]')) {
    find('.capture-open[aria-label="Jedi_text.png"]').click()
    window.ocrStep = 1
  } else if (step === 1 && toggle) {
    toggle.click()
    window.ocrStep = 2
  } else if (step === 2 && field) {
    if (!field.value.includes('JEDI') || !field.value.includes('12345')) {
      document.title = 'ocr-error unexpected text'
      return
    }
    field.value = 'JEDI corrected 54321'
    field.dispatchEvent(new Event('input', {bubbles:true}))
    window.ocrStep = 3
  } else if (step === 3 && field?.value === 'JEDI corrected 54321') {
    toggle.click()
    window.ocrStep = 4
  } else if (step === 4 && !field && toggle) {
    toggle.click()
    window.ocrStep = 5
  } else if (step === 5 && field?.value === 'JEDI corrected 54321') {
    if (window.checkCopy) {
      const copy = find('.ocr-foot .primary')
      window.copyLabel = copy.innerText
      copy.click()
      window.ocrStep = 8
    } else window.ocrStep = 9
  } else if (step === 8) {
    const copy = find('.ocr-foot .primary')
    if (!copy.disabled && copy.innerText !== window.copyLabel) document.title = 'ocr-read-copy'
  } else if (step === 9) {
    find('.ocr-foot .ocr-btn:not(.primary)').click()
    window.ocrStep = 10
  } else if (step === 10 && find('.ask-text')?.textContent === 'JEDI corrected 54321' && find('.ask-preview')?.naturalWidth) {
    const question = find('.ask-layer textarea')
    if (!find('.ask-send').disabled || question.value) {
      document.title = 'ocr-error unexpected initial question'
      return
    }
    question.value = 'What is the corrected number?'
    question.dispatchEvent(new Event('input', {bubbles:true}))
    find('.ask-remove').click()
    window.ocrStep = 11
  } else if (step === 11 && !find('.ask-preview') && find('.ask-text')) {
    find('.ask-remove').click()
    find('.ask-excerpt input').click()
    window.ocrStep = 12
  } else if (step === 12 && find('.ask-preview')?.naturalWidth && !find('.ask-text')) {
    find('.ask-excerpt input').click()
    window.ocrStep = 13
  } else if (step === 13 && find('.ask-text')?.textContent === 'JEDI corrected 54321') {
    const question = find('.ask-layer textarea')
    if (question.value !== 'What is the corrected number?' || find('.ask-send').disabled) {
      document.title = 'ocr-error lost question or unavailable attachment'
      return
    }
    question.focus()
    question.dispatchEvent(new KeyboardEvent('keydown', {key:'Escape', bubbles:true, cancelable:true}))
    window.ocrStep = 14
  } else if (step === 14 && !find('.ask-layer') && field?.value === 'JEDI corrected 54321') {
    find('.strip-thumb[aria-label="Jedi_fixture.png"]').click()
    window.ocrStep = 6
  } else if (step === 6 && !field && toggle && find('.strip-thumb.current[aria-label="Jedi_fixture.png"]')) {
    toggle.click()
    window.ocrStep = 7
  } else if (step === 7 && field) {
    document.title = field.value === '' ? 'ocr-ok' : 'ocr-error stale text'
  }
})()"#;
