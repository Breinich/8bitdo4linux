//! GTK test: the two colour wheels of an effect sit next to each other in the wide window; the
//! fields below them must not widen a wheel so much that they stack.
//!
//! Needs a display and the mock daemon; run it like `ui_unplug`.

use adw::prelude::*;
use eightbitdo4linux_app::{
    client,
    device::{DeviceView, Target},
};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

fn pump(ms: u64) {
    let end = std::time::Instant::now() + Duration::from_millis(ms);
    while std::time::Instant::now() < end {
        gtk::glib::MainContext::default().iteration(false);
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The two colour wheels of an effect sit next to each other in the wide window; the fields below
/// them must not widen a wheel so much that they stack.
#[test]
#[ignore = "needs a display and the mock daemon"]
fn the_two_colour_wheels_are_next_to_each_other() {
    let mut mock = Command::new(std::env::var("MOCK").expect("MOCK")).env("MOCK_STABLE", "1").spawn().unwrap();
    std::thread::sleep(Duration::from_secs(1));
    let path = std::path::PathBuf::from(std::env::var("EIGHTBITDO4LINUX_SOCKET").unwrap());
    let state = client::request(&path, 1, &["status".to_owned()], &mut |_| {}).unwrap();
    let devices: Vec<client::Device> = serde_json::from_value(state["devices"].clone()).unwrap();

    adw::init().unwrap();
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    let app = adw::Application::builder().application_id("test.wheels").build();
    app.register(gtk::gio::Cancellable::NONE).unwrap();
    let win = adw::ApplicationWindow::builder().application(&app).default_width(1200).default_height(800).build();
    let view = DeviceView::new(
        &win,
        path.clone(),
        Some(&devices[0]),
        true,
        Target::Slot(0),
        Rc::default(),
        Rc::new(|_, _| {}),
    );
    let nav = adw::NavigationView::new();
    nav.push(&view.nav_page);
    win.set_content(Some(&nav));
    win.present();
    view.ctl.start();
    view.show("lighting");
    pump(3000);
    fn wheels(w: &gtk::Widget, out: &mut Vec<gtk::DrawingArea>) {
        if let Some(a) = w.downcast_ref::<gtk::DrawingArea>()
            && w.is_mapped()
            && (0..a.observe_controllers().n_items())
                .any(|i| a.observe_controllers().item(i).is_some_and(|c| c.is::<gtk::GestureDrag>()))
        {
            out.push(a.clone());
        }
        let mut c = w.first_child();
        while let Some(w) = c {
            wheels(&w, out);
            c = w.next_sibling();
        }
    }
    let mut found = Vec::new();
    wheels(win.upcast_ref(), &mut found);
    assert_eq!(found.len(), 2, "the two wheels of the effect");
    let at = |x: &gtk::DrawingArea| x.compute_bounds(&win).expect("on the window");
    let (a, b) = (at(&found[0]), at(&found[1]));
    assert!((a.y() - b.y()).abs() < 1.0, "the wheels are not side by side: {a:?} {b:?}");
    assert!((a.x() - b.x()).abs() > 100.0, "the wheels are not two: {a:?} {b:?}");
    let _ = mock.kill();
    let _ = mock.wait();
}
