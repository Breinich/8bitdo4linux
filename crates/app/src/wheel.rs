//! A colour picker for LED colours, shown on the page: a colour wheel (hue around, saturation towards the
//! edge), a hex field and the vendor app's pure presets. A colour is the colour the controller gets:
//! the lights mix red, green and blue additively, so a colour can be dim, and the wheel keeps how
//! bright a colour is while it changes its hue and saturation. The hex field shows the colour and
//! takes one as `#rrggbb`, `rrggbb`, `#rgb` or `rgb`, and three number fields take and show its
//! red, green and blue (0 to 255). Pages that darken the colour themselves (the second colour of the
//! ring light) tell the picker with [`ColourPick::set_shade`]; the fields then show the darkened
//! colour.

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;

use gtk::prelude::*;

pub type Rgb = (u8, u8, u8);
type SetHook = Box<dyn Fn(Rgb, bool)>;

/// Hue (0..1, 0 = red) and saturation (0..1) at full brightness to RGB.
pub fn hs_to_rgb(h: f64, s: f64) -> Rgb {
    let s = s.clamp(0.0, 1.0);
    let h6 = h.rem_euclid(1.0) * 6.0;
    let f = h6 - h6.floor();
    let (p, q, t) = (1.0 - s, 1.0 - s * f, 1.0 - s * (1.0 - f));
    let (r, g, b) = match h6.floor() as u8 {
        0 => (1.0, t, p),
        1 => (q, 1.0, p),
        2 => (p, 1.0, t),
        3 => (p, q, 1.0),
        4 => (t, p, 1.0),
        _ => (1.0, p, q),
    };
    let to8 = |v: f64| (v * 255.0).round() as u8;
    (to8(r), to8(g), to8(b))
}

/// Hue and saturation of a colour (its brightness is ignored).
pub fn rgb_to_hs((r, g, b): Rgb) -> (f64, f64) {
    let (r, g, b) = (f64::from(r), f64::from(g), f64::from(b));
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    if max <= 0.0 || max == min {
        return (0.0, 0.0);
    }
    let d = max - min;
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h / 6.0, d / max)
}

/// The colour `c` at the brightness `v` (0..=255), as the lights get it.
pub fn dim(c: Rgb, v: u8) -> Rgb {
    let f = |c: u8| ((u16::from(c) * u16::from(v) + 127) / 255) as u8;
    (f(c.0), f(c.1), f(c.2))
}

/// A colour as one of full brightness for the wheel and how bright it is; [`dim`] gives it back
/// exactly. `None` for black, which has no hue and so no place on the wheel.
pub fn split(c: Rgb) -> Option<(Rgb, u8)> {
    let v = c.0.max(c.1).max(c.2);
    if v == 0 {
        return None;
    }
    let full = |c: u8| ((u16::from(c) * 255 + u16::from(v) / 2) / u16::from(v)) as u8;
    Some(((full(c.0), full(c.1), full(c.2)), v))
}

/// The colour as the hex field shows it.
pub fn hex(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2)
}

/// Reads `#rrggbb`, `rrggbb`, `#rgb` or `rgb`, in either case; `None` for anything else.
pub fn parse_hex(s: &str) -> Option<Rgb> {
    let s = s.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |s: &str| u8::from_str_radix(s, 16).ok();
    match s.len() {
        6 => Some((byte(&s[0..2])?, byte(&s[2..4])?, byte(&s[4..6])?)),
        3 => {
            let n = |i: usize| byte(&s[i..i + 1]).map(|v| v * 17);
            Some((n(0)?, n(1)?, n(2)?))
        }
        _ => None,
    }
}

/// How the page darkens the wheel colour: the brightness of the page's slider.
struct Shade {
    get: Box<dyn Fn() -> u8>,
    set: Box<dyn Fn(u8)>,
}

const SIZE: i32 = 164;

pub struct ColourPick {
    /// The wheel, the hex field and the presets (the caller puts it on a card).
    pub panel: gtk::Box,
    wheel: gtk::DrawingArea,
    hex: gtk::Entry,
    numbers: [gtk::Entry; 3],
    /// The fields are being written, not used.
    updating: Cell<bool>,
    shade: RefCell<Option<Rc<Shade>>>,
    rgb: Cell<Rgb>,
    /// Shown while dragging; the colour of the last movement is always reported on release.
    preview: Cell<Option<Rgb>>,
    drag_start: Cell<(f64, f64)>,
    /// Called on every change; `true` when the user made it.
    on_set: RefCell<Vec<SetHook>>,
    /// Whether to report every movement of a drag too.
    live: Box<dyn Fn() -> bool>,
}

impl ColourPick {
    pub fn new(name: &str, live: impl Fn() -> bool + 'static) -> Rc<ColourPick> {
        let wheel =
            gtk::DrawingArea::builder().content_width(SIZE).content_height(SIZE).halign(gtk::Align::Center).build();
        wheel.update_property(&[gtk::accessible::Property::Label(&format!("{name}: color wheel"))]);
        let hex = gtk::Entry::builder()
            .width_chars(8)
            .max_width_chars(8)
            .max_length(9)
            .halign(gtk::Align::Center)
            .placeholder_text("#rrggbb")
            .tooltip_text("Hex colour, like #ff6000. How bright it shines is the Brightness slider.")
            .build();
        hex.update_property(&[gtk::accessible::Property::Label(&format!("{name}: hex colour"))]);
        let numbers_row = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).css_classes(["numbers"]).build();
        let channels = ["Red", "Green", "Blue"];
        let numbers: [gtk::Entry; 3] = std::array::from_fn(|k| {
            let field = gtk::Entry::builder()
                .width_chars(3)
                .max_width_chars(3)
                .max_length(3)
                .xalign(0.5)
                .input_purpose(gtk::InputPurpose::Digits)
                .tooltip_text(format!("{} (0 to 255)", channels[k]))
                .css_classes(["channel"])
                .build();
            field.update_property(&[gtk::accessible::Property::Label(&format!("{name}: {}", channels[k]))]);
            numbers_row.append(&field);
            field
        });
        let panel = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).build();
        let pick = Rc::new(ColourPick {
            panel,
            wheel,
            hex,
            numbers,
            updating: Cell::default(),
            shade: RefCell::default(),
            rgb: Cell::new((255, 255, 255)),
            preview: Cell::new(None),
            drag_start: Cell::new((0.0, 0.0)),
            on_set: RefCell::default(),
            live: Box::new(live),
        });

        let image = wheel_image();
        let w = Rc::downgrade(&pick);
        pick.wheel.set_draw_func(move |area, cr, _, _| {
            let Some(p) = w.upgrade() else { return };
            // Custom drawing does not fade with the widget: dim it by hand while insensitive.
            if !area.is_sensitive() {
                cr.push_group();
            }
            if let Some(img) = &image {
                let _ = cr.set_source_surface(img, 0.0, 0.0);
                let _ = cr.paint();
            }
            let (h, s) = rgb_to_hs(p.preview.get().unwrap_or(p.rgb.get()));
            // Drawn a little further in at the rim, or the edge of the picture would cut it off.
            let (x, y) = point_of(h, s.min(1.0 - 9.0 / (f64::from(SIZE) / 2.0)));
            cr.arc(x, y, 7.0, 0.0, 2.0 * PI);
            cr.set_source_rgb(1.0, 1.0, 1.0);
            cr.set_line_width(3.0);
            let _ = cr.stroke_preserve();
            cr.set_source_rgb(0.0, 0.0, 0.0);
            cr.set_line_width(1.0);
            let _ = cr.stroke();
            if !area.is_sensitive() {
                let _ = cr.pop_group_to_source();
                let _ = cr.paint_with_alpha(0.35);
            }
        });

        let drag = gtk::GestureDrag::new();
        let w = Rc::downgrade(&pick);
        drag.connect_drag_begin(move |_, x, y| {
            if let Some(p) = w.upgrade() {
                p.drag_start.set((x, y));
                p.show_preview(x, y);
            }
        });
        let w = Rc::downgrade(&pick);
        drag.connect_drag_update(move |_, dx, dy| {
            if let Some(p) = w.upgrade() {
                let (x, y) = p.drag_start.get();
                p.show_preview(x + dx, y + dy);
            }
        });
        let w = Rc::downgrade(&pick);
        drag.connect_drag_end(move |_, _, _| {
            if let Some(p) = w.upgrade()
                && let Some(c) = p.preview.take()
            {
                p.set(c, true);
            }
        });
        pick.wheel.add_controller(drag);

        let presets = gtk::Box::builder()
            .spacing(2)
            .halign(gtk::Align::Center)
            .margin_bottom(10)
            .css_classes(["presets"])
            .build();
        for (rgb, name) in crate::model::LED_PRESETS {
            let dot = gtk::DrawingArea::builder().content_width(16).content_height(16).build();
            dot.set_draw_func(move |_, cr, w, h| {
                let (w, h) = (f64::from(w), f64::from(h));
                cr.arc(w / 2.0, h / 2.0, w.min(h) / 2.0, 0.0, 2.0 * PI);
                cr.set_source_rgb(f64::from(rgb.0) / 255.0, f64::from(rgb.1) / 255.0, f64::from(rgb.2) / 255.0);
                let _ = cr.fill();
            });
            let b = gtk::Button::builder()
                .child(&dot)
                .css_classes(["flat", "circular", "swatch"])
                .tooltip_text(name)
                .build();
            b.update_property(&[gtk::accessible::Property::Label(name)]);
            let w = Rc::downgrade(&pick);
            b.connect_clicked(move |_| {
                if let Some(p) = w.upgrade() {
                    p.set(rgb, true);
                }
            });
            presets.append(&b);
        }
        let w = Rc::downgrade(&pick);
        pick.hex.connect_activate(move |entry| {
            if let Some(p) = w.upgrade() {
                p.take_hex(entry.text().as_str());
            }
        });
        let w = Rc::downgrade(&pick);
        let leave = gtk::EventControllerFocus::new();
        leave.connect_leave(move |_| {
            if let Some(p) = w.upgrade() {
                p.take_hex(p.hex.text().as_str());
            }
        });
        pick.hex.add_controller(leave);
        for field in &pick.numbers {
            let w = Rc::downgrade(&pick);
            field.connect_activate(move |_| {
                if let Some(p) = w.upgrade() {
                    p.take_numbers();
                }
            });
            let w = Rc::downgrade(&pick);
            let leave = gtk::EventControllerFocus::new();
            leave.connect_leave(move |_| {
                if let Some(p) = w.upgrade() {
                    p.take_numbers();
                }
            });
            field.add_controller(leave);
        }
        pick.wheel.set_margin_top(14);
        pick.panel.append(&pick.wheel);
        pick.panel.append(&presets);
        pick.panel.append(&pick.hex);
        pick.panel.append(&numbers_row);
        pick.show_fields();
        pick
    }

    /// The brightness with which the page darkens the wheel colour; without one the picker holds the
    /// colour the controller gets itself.
    fn shade(&self) -> Option<Rc<Shade>> {
        self.shade.borrow().clone()
    }

    /// Tells the picker how the page darkens its colour. The fields then show and take the colour
    /// the controller gets, the wheel colour times this brightness.
    pub fn set_shade(&self, get: impl Fn() -> u8 + 'static, set: impl Fn(u8) + 'static) {
        *self.shade.borrow_mut() = Some(Rc::new(Shade { get: Box::new(get), set: Box::new(set) }));
        self.show_fields();
    }

    /// The colour the controller gets: the wheel colour times the brightness of the page.
    fn effective(&self) -> Rgb {
        match self.shade() {
            Some(s) => dim(self.rgb.get(), (s.get)()),
            None => self.rgb.get(),
        }
    }

    /// Writes the colour into the hex field and the three number fields; a text or number that was
    /// typed and not taken yet is replaced when the page's brightness changes.
    pub fn show_fields(&self) {
        let c = self.effective();
        let text = hex(c);
        if self.hex.text().as_str() != text {
            self.hex.set_text(&text);
        }
        self.updating.set(true);
        for (field, v) in self.numbers.iter().zip([c.0, c.1, c.2]) {
            let text = v.to_string();
            if field.text().as_str() != text {
                field.set_text(&text);
            }
        }
        self.updating.set(false);
    }

    /// Takes the three numbers as the colour the controller gets; when one of them is no number
    /// from 0 to 255, the fields show the colour again.
    fn take_numbers(&self) {
        if self.updating.get() {
            return;
        }
        let parsed: Option<Vec<u8>> = self.numbers.iter().map(|f| f.text().trim().parse::<u8>().ok()).collect();
        match parsed.as_deref() {
            Some([r, g, b]) => self.take_colour((*r, *g, *b)),
            _ => self.show_fields(),
        }
    }

    /// Takes the hex field as the colour the controller gets.
    fn take_hex(&self, text: &str) {
        match parse_hex(text) {
            Some(typed) => self.take_colour(typed),
            None => self.show_fields(),
        }
    }

    /// Takes a colour (the hex field or the three numbers) as the colour the controller gets. A page
    /// that darkens the colour itself takes the typed colour's brightest channel for its brightness,
    /// so it is written as typed; black has no hue there and is not taken.
    fn take_colour(&self, typed: Rgb) {
        let shade = self.shade();
        let (rgb, v) = match (&shade, split(typed)) {
            (Some(_), Some((full, v))) => (full, Some(v)),
            (Some(_), None) => {
                self.show_fields();
                return;
            }
            (None, _) => (typed, None),
        };
        // The brightness first: its listener shows the fields, which the colour of `set` corrects.
        if let (Some(s), Some(v)) = (&shade, v)
            && (s.get)() != v
        {
            (s.set)(v);
        }
        if rgb != self.rgb.get() {
            self.set(rgb, true);
        }
        self.show_fields();
    }

    fn show_preview(&self, x: f64, y: f64) {
        let c = f64::from(SIZE) / 2.0;
        let (dx, dy) = (x - c, y - c);
        let s = (dx.hypot(dy) / c).min(1.0);
        let h = (dy.atan2(dx) / (2.0 * PI)).rem_euclid(1.0);
        // The wheel keeps how bright the colour is; a colour that is off goes to full brightness.
        let v = self.rgb.get().0.max(self.rgb.get().1).max(self.rgb.get().2);
        let rgb = dim(hs_to_rgb(h, s), if v == 0 { 255 } else { v });
        self.preview.set(Some(rgb));
        self.wheel.queue_draw();
        if (self.live)() && rgb != self.rgb.get() {
            self.set(rgb, true);
        }
    }

    /// Sets the colour; `user` tells the change hook whether the user made the change.
    pub fn set(&self, rgb: Rgb, user: bool) {
        self.rgb.set(rgb);
        self.wheel.queue_draw();
        self.show_fields();
        self.on_set.borrow().iter().for_each(|f| f(rgb, user));
    }

    /// Lets the user pick, or greys the wheel and presets out (other widgets on the panel stay).
    pub fn set_pickable(&self, on: bool) {
        let mut c = self.panel.first_child();
        while let Some(w) = c {
            if w == self.wheel.clone().upcast::<gtk::Widget>()
                || w == self.hex.clone().upcast::<gtk::Widget>()
                || w.has_css_class("numbers")
                || w.has_css_class("presets")
            {
                w.set_sensitive(on);
            }
            c = w.next_sibling();
        }
    }

    pub fn rgb(&self) -> Rgb {
        self.rgb.get()
    }

    pub fn connect_set(&self, f: impl Fn(Rgb, bool) + 'static) {
        self.on_set.borrow_mut().push(Box::new(f));
    }
}

/// Wheel position of a hue and saturation (hue 0 = red on the right, turning clockwise on screen).
fn point_of(h: f64, s: f64) -> (f64, f64) {
    let c = f64::from(SIZE) / 2.0;
    let a = h * 2.0 * PI;
    (c + a.cos() * s * (c - 1.0), c + a.sin() * s * (c - 1.0))
}

fn wheel_image() -> Option<gtk::cairo::ImageSurface> {
    let mut img = gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, SIZE, SIZE).ok()?;
    let stride = img.stride() as usize;
    {
        let mut data = img.data().ok()?;
        let c = f64::from(SIZE) / 2.0;
        for y in 0..SIZE as usize {
            for x in 0..SIZE as usize {
                let (dx, dy) = (x as f64 + 0.5 - c, y as f64 + 0.5 - c);
                let d = dx.hypot(dy) / c;
                // Soft edge over one pixel; premultiplied BGRA.
                let alpha = (c * (1.0 - d) + 0.5).clamp(0.0, 1.0);
                let (r, g, b) = hs_to_rgb(dy.atan2(dx) / (2.0 * PI), d.min(1.0));
                let pm = |v: u8| (f64::from(v) * alpha).round() as u8;
                let o = y * stride + x * 4;
                data[o] = pm(b);
                data[o + 1] = pm(g);
                data[o + 2] = pm(r);
                data[o + 3] = (alpha * 255.0).round() as u8;
            }
        }
    }
    Some(img)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The wheel must give back the colour a profile holds (at full brightness), or opening and
    /// closing the picker would change a light without the user picking anything.
    #[test]
    fn full_brightness_colours_survive_the_wheel() {
        for (rgb, _) in crate::model::LED_PRESETS {
            let (h, s) = rgb_to_hs(rgb);
            assert_eq!(hs_to_rgb(h, s), rgb);
        }
        assert_eq!(hs_to_rgb(0.0, 0.0), (255, 255, 255), "the centre is white");
        assert_eq!(rgb_to_hs((0, 0, 0)), (0.0, 0.0));
    }

    #[test]
    fn hex_reads_and_writes_colours() {
        assert_eq!(parse_hex("#ff6000"), Some((0xff, 0x60, 0x00)));
        assert_eq!(parse_hex("FF6000"), Some((0xff, 0x60, 0x00)));
        assert_eq!(parse_hex(" #F60 "), Some((0xff, 0x66, 0x00)));
        assert_eq!(parse_hex("f60"), Some((0xff, 0x66, 0x00)));
        assert_eq!(hex((0xff, 0x60, 0x00)), "#ff6000");
        for bad in ["", "#", "#ff60", "#ff60000", "zzzzzz", "#-12345", "0xff6000", "#ff 600"] {
            assert_eq!(parse_hex(bad), None, "{bad:?}");
        }
    }

    /// Typing a colour must give exactly that colour at the controller: the wheel keeps hue and
    /// saturation, the brightness of the page becomes the brightest channel, and the two together
    /// give every channel back.
    #[test]
    fn a_typed_colour_reaches_the_controller_as_typed() {
        for v in 1..=255u8 {
            for c in 0..=v {
                let full = ((u16::from(c) * 255 + u16::from(v) / 2) / u16::from(v)) as u8;
                assert_eq!(dim((full, 0, 0), v).0, c, "channel {c} at brightness {v}");
            }
        }
        assert_eq!(split((0, 0, 16)), Some(((0, 0, 255), 16)));
        assert_eq!(split((0, 0, 0)), None, "black has no place on the wheel");
    }

    /// The wheel changes hue and saturation only: a dim colour stays as dim as it was.
    #[test]
    fn a_dim_colour_stays_dim_under_the_wheel() {
        let (h, s) = rgb_to_hs((0x80, 0x40, 0x20));
        for v in [1u8, 0x20, 0x80, 0xff] {
            let c = dim(hs_to_rgb(h, s), v);
            assert_eq!(c.0.max(c.1).max(c.2), v, "brightness {v}");
        }
    }
}
