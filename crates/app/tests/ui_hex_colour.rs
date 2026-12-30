//! GTK regression test: a colour typed as hex is the colour the controller gets, other colours do
//! not change with it, and the Brightness slider and the hex field follow each other. The mock
//! controller shows the Fire Ring effect, so the first colour wheel of the page is its ring colour.
//!
//! Needs a display and the mock daemon; run it like `ui_unplug`.

mod app;

use adw::prelude::*;
use app::{App, pump};

fn hex_field(app: &App) -> gtk::Entry {
    app.find::<gtk::Entry>(|e| e.placeholder_text().is_some_and(|t| t == "#rrggbb")).expect("a hex field")
}

fn brightness(app: &App) -> gtk::Scale {
    app.find::<gtk::Scale>(|s| s.adjustment().upper() == 255.0).expect("brightness")
}

/// The three numbers of the first colour picker on the page.
fn numbers(app: &App) -> Vec<gtk::Entry> {
    fn walk(w: &gtk::Widget, out: &mut Vec<gtk::Entry>) {
        if let Some(e) = w.downcast_ref::<gtk::Entry>()
            && w.is_mapped()
            && e.has_css_class("channel")
        {
            out.push(e.clone());
        }
        let mut c = w.first_child();
        while let Some(w) = c {
            walk(&w, out);
            c = w.next_sibling();
        }
    }
    let mut out = Vec::new();
    walk(app.win.upcast_ref(), &mut out);
    out.truncate(3);
    out
}

/// Types a number into one of the three fields and takes it.
fn type_number(field: &gtk::Entry, value: u8) {
    field.set_text(&value.to_string());
    field.emit_by_name::<()>("activate", &[]);
}

/// Types into the hex field and takes it, as Enter or leaving the field does.
fn type_hex(app: &App, text: &str) {
    let entry = hex_field(app);
    entry.set_text(text);
    entry.emit_by_name::<()>("activate", &[]);
    pump(300);
}

#[test]
#[ignore = "needs a display and the mock daemon"]
fn a_typed_hex_colour_is_written_as_typed_and_the_slider_follows() {
    let app = App::start(None);
    gtk::Settings::default().unwrap().set_gtk_enable_animations(false);
    app.open("Profile 2: Racing");
    app.section("lighting");
    pump(2500);

    let ring = || app.stored(1).hotwheel.colour.0;
    let behind = || app.stored(1).hotwheel.background.0;
    brightness(&app).set_value(50.0);
    pump(2600);
    let other = behind();

    // A dim colour typed in is the colour of this light as typed, and nothing else changes.
    type_hex(&app, "#804020");
    assert_eq!(hex_field(&app).text(), "#804020");
    pump(2600);
    assert_eq!(ring(), 0x0080_4020, "as typed");
    assert_eq!(behind(), other, "the other colour is not darkened with it");
    assert_eq!(brightness(&app).value(), 128.0, "the slider shows the brightest channel now");

    // The slider darkens all colours from there; the hex field follows.
    brightness(&app).set_value(255.0);
    pump(300);
    assert_eq!(hex_field(&app).text(), "#ff8040", "the hue and saturation of the typed colour");
    brightness(&app).set_value(64.0);
    pump(300);
    assert_eq!(hex_field(&app).text(), "#402010", "a quarter of it");
    pump(2600);
    assert_eq!(ring(), 0x0040_2010);

    // Short form and no hash work too; a colour brighter than the rest sets the slider.
    type_hex(&app, "f60");
    assert_eq!(brightness(&app).value(), 255.0);
    assert_eq!(hex_field(&app).text(), "#ff6600", "shown in the one form");
    pump(2600);
    assert_eq!(ring(), 0x00ff_6600);

    // What is no colour changes nothing and shows the colour again.
    type_hex(&app, "#zzzzzz");
    assert_eq!(hex_field(&app).text(), "#ff6600");
    assert_eq!(ring(), 0x00ff_6600);

    // A light that is off is a colour too: black is written as typed.
    type_hex(&app, "#000000");
    assert_eq!(hex_field(&app).text(), "#000000");
    pump(2600);
    assert_eq!(ring(), 0);

    // The three numbers show the colour and change it too, as the hex field does.
    type_hex(&app, "#804020");
    let fields = numbers(&app);
    let shown: Vec<String> = fields.iter().map(|f| f.text().to_string()).collect();
    assert_eq!(shown, ["128", "64", "32"]);
    type_number(&fields[2], 255);
    pump(300);
    assert_eq!(hex_field(&app).text(), "#8040ff");
    pump(2600);
    assert_eq!(ring(), 0x0080_40ff);
    type_number(&fields[0], 16);
    pump(300);
    assert_eq!(hex_field(&app).text(), "#1040ff");
    pump(2600);
    assert_eq!(ring(), 0x0010_40ff);
    // What is no number puts the fields right and changes nothing.
    fields[1].set_text("300");
    fields[1].emit_by_name::<()>("activate", &[]);
    pump(300);
    assert_eq!(fields[1].text(), "64");
    assert_eq!(ring(), 0x0010_40ff);
}
