//! The bar for editing a region, which comes up over the footer when a region is double clicked with the region names showing: on
//! one line, a small icon with what kind of ground the region is, a box for its name, the country that has it (a list opens above
//! it), and a button to save and one to put it away. It takes no more of the screen than its one line, so the map stays in sight.
//! Enter saves and Esc puts it away.

use macroquad::prelude::*;
use nworld_view::style::{self, Style, Weight};

use crate::country_menu::fit;
use crate::hud::{FOOTER_HEIGHT, MARGIN};
use crate::popup::{self, Icon, NO_COUNTRY};
use crate::{region_name, text};

const BAR_WIDTH: f32 = 780.0;
const BAR_HEIGHT: f32 = 64.0;
const PAD: f32 = 12.0;
const CONTROL: f32 = 40.0;
const KIND_WIDTH: f32 = 74.0;
const COUNTRY_WIDTH: f32 = 210.0;
/// The height of a row of the list of countries, and the most rows it shows before it scrolls.
const ROW: f32 = 32.0;
const MOST_ROWS: usize = 7;
/// How long Backspace is held before it starts repeating, and the gap between repeats, in seconds.
const REPEAT_DELAY: f32 = 0.4;
const REPEAT_EVERY: f32 = 0.04;
/// The color of the dot of a region that belongs to no country.
const NO_COUNTRY_DOT: Color = Color::new(0.6, 0.6, 0.64, 1.0);

/// What is being typed in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Name,
    Country,
}

pub struct RegionBar {
    /// What kind of ground the region is, in a few words ("land").
    kind: String,
    /// Something to know about giving it to another country, such as why it can't be.
    note: Option<String>,
    name: String,
    country: String,
    /// The choices of country, "No country" first, each with its color.
    countries: Vec<(String, Color)>,
    focus: Focus,
    /// Whether the list of countries is showing, and which row of it is chosen with the arrow keys, if one is.
    open: bool,
    highlight: Option<usize>,
    error: Option<String>,
    /// How long Backspace has been held, for repeating it.
    backspace_held: f32,
    /// Set until it has been drawn once, so the click that brought it up isn't also a click on it.
    fresh: bool,
    /// Set when it was cancelled with the mouse, until `take_cancel` takes it.
    cancelled: bool,
}

impl RegionBar {
    /// A bar for a region of `kind` (land, shallow water and so on) with the name `current`, which can be blank, held by the country
    /// called `owner`, or by none if that is empty, to be changed to one of `countries`, each with its color, or to none. `note` is
    /// something to know about giving it to another country.
    pub fn new(current: &str, kind: &str, owner: &str, countries: Vec<(String, Color)>, note: Option<&str>) -> Self {
        let mut options = vec![(NO_COUNTRY.to_owned(), NO_COUNTRY_DOT)];
        options.extend(countries);
        Self {
            kind: kind.to_owned(),
            note: note.map(str::to_owned),
            name: current.to_owned(),
            country: if owner.is_empty() { NO_COUNTRY.to_owned() } else { owner.to_owned() },
            countries: options,
            focus: Focus::Name,
            open: false,
            highlight: None,
            error: None,
            backspace_held: 0.0,
            fresh: true,
            cancelled: false,
        }
    }

    /// Whether it was put away with the mouse since this was last asked. The caller is to drop it, as Esc does.
    pub fn take_cancel(&mut self) -> bool {
        std::mem::take(&mut self.cancelled)
    }

    /// Shows why what was typed couldn't be used, which is something only the caller finds out.
    pub fn fail(&mut self, message: String) {
        self.error = Some(message);
    }

    /// Closes the list of countries if it is showing, and says whether it was. Esc does this before it does anything else.
    pub fn close_dropdown(&mut self) -> bool {
        let was_open = self.open;
        self.open = false;
        self.highlight = None;
        was_open
    }

    /// The place in `countries` of the one that is chosen.
    fn chosen(&self) -> usize {
        self.countries.iter().position(|(name, _)| *name == self.country).unwrap_or(0)
    }

    /// Where the bar is: over the footer, in the middle.
    fn rect() -> Rect {
        let width = BAR_WIDTH.min(screen_width() - MARGIN * 2.0);
        Rect::new((screen_width() - width) * 0.5, screen_height() - FOOTER_HEIGHT - MARGIN - BAR_HEIGHT, width, BAR_HEIGHT)
    }

    fn pick(&mut self, place: usize) {
        if let Some((name, _)) = self.countries.get(place) {
            self.country = name.clone();
        }
        self.open = false;
        self.highlight = None;
        self.error = None;
    }

    /// Takes the keyboard and mouse for this frame and draws the bar. Returns the name and the country when they are given.
    pub fn show(&mut self, style: &Style) -> Option<Vec<String>> {
        self.type_in();
        let checked = region_name::clean_name(&self.name);

        let bar = Self::rect();
        let mouse = Vec2::from(mouse_position());
        let fresh = std::mem::take(&mut self.fresh);
        let clicked = !fresh && is_mouse_button_pressed(MouseButton::Left);
        style::card(bar, 14.0, style::PANEL);

        // The icon, with what kind of ground it is.
        let badge = Rect::new(bar.x + PAD, bar.y + (bar.h - CONTROL) * 0.5, CONTROL, CONTROL);
        style::rounded_rect(badge, 10.0, style::ACCENT_SOFT);
        popup::draw_icon(Icon::Region, badge);
        let kind_x = badge.right() + 10.0;
        style.text_mid("Region", kind_x, bar.center().y - 8.0, 13, Weight::Semibold, style::TEXT);
        let kind = fit(style, &self.kind, 12, Weight::Regular, KIND_WIDTH - 10.0);
        style.text_mid(&kind, kind_x, bar.center().y + 9.0, 12, Weight::Regular, style::TEXT_MUTED);

        // The buttons at the right, and the country before them, and the name taking the rest.
        let cancel = Rect::new(bar.right() - PAD - CONTROL, badge.y, CONTROL, CONTROL);
        let save = Rect::new(cancel.x - 8.0 - CONTROL, badge.y, CONTROL, CONTROL);
        let chip = Rect::new(save.x - 12.0 - COUNTRY_WIDTH, badge.y, COUNTRY_WIDTH, CONTROL);
        let field = Rect::new(kind_x + KIND_WIDTH, badge.y, chip.x - 12.0 - kind_x - KIND_WIDTH, CONTROL);

        // The list of countries, above the chip, if it is showing. A click on it picks a row, and nothing under it gets that click.
        let rows = self.countries.len().min(MOST_ROWS);
        let list = (self.open && rows > 0).then(|| Rect::new(chip.x, chip.y - 6.0 - rows as f32 * ROW - 12.0, chip.w, rows as f32 * ROW + 12.0));
        let over_list = list.is_some_and(|l| l.contains(mouse));
        let first = self.chosen().saturating_sub(rows.saturating_sub(1)).min(self.countries.len() - rows);
        let first = self.highlight.map_or(first, |h| first.max((h + 1).saturating_sub(rows)).min(h));
        if let (Some(list), true) = (list, clicked && over_list) {
            let row = ((mouse.y - list.y - 6.0) / ROW).floor();
            if row >= 0.0 && (row as usize) < rows {
                self.pick(first + row as usize);
            }
        } else if clicked && chip.contains(mouse) {
            self.focus = Focus::Country;
            self.open = !self.open;
            self.highlight = self.open.then(|| self.chosen());
        } else if clicked {
            if field.contains(mouse) {
                self.focus = Focus::Name;
            }
            self.open = false;
            self.highlight = None;
        }

        // What is said above the bar: why it can't be saved, or what to know about giving the region away.
        if let Some(message) = self.error.as_deref().map(|e| (e, style::ERROR)).or_else(|| self.note.as_deref().map(|n| (n, style::TEXT_MUTED))) {
            let width = style.measure(message.0, 13, Weight::Regular).width + 28.0;
            let panel = Rect::new(bar.x, bar.y - 10.0 - 32.0, width.min(bar.w), 32.0);
            style::card(panel, 10.0, style::GLASS);
            let text = fit(style, message.0, 13, Weight::Regular, panel.w - 28.0);
            style.text_mid(&text, panel.x + 14.0, panel.center().y, 13, Weight::Regular, message.1);
        }

        // The name.
        let focused = self.focus == Focus::Name;
        style::rounded_rect(field, 10.0, style::FIELD);
        style::rounded_rect_lines(field, 10.0, if focused { 2.0 } else { 1.0 }, if focused { style::ACCENT } else { style::BORDER_STRONG });
        let inner = Rect::new(field.x + 14.0, field.y, field.w - 28.0, field.h);
        if self.name.is_empty() {
            style.text_mid("Region name (leave blank for none)", inner.x, inner.center().y, 16, Weight::Regular, Color::new(1.0, 1.0, 1.0, 0.28));
        }
        // A name wider than the box shows its end, where the typing is.
        let mut shown: &str = &self.name;
        while style.measure(shown, 16, Weight::Regular).width > inner.w - 4.0 {
            let mut chars = shown.chars();
            chars.next();
            shown = chars.as_str();
        }
        style.text_mid(shown, inner.x, inner.center().y, 16, Weight::Regular, style::TEXT);
        if focused && (get_time() * 1.6) as i64 % 2 == 0 {
            let end = inner.x + style.measure(shown, 16, Weight::Regular).width + 2.0;
            draw_rectangle(end, field.center().y - 9.0, 2.0, 18.0, style::ACCENT);
        }

        // The country: a dot of its color, its name, and a mark that it has a list.
        let in_country = self.focus == Focus::Country;
        style::rounded_rect(chip, 10.0, style::FIELD);
        style::rounded_rect_lines(chip, 10.0, if in_country { 2.0 } else { 1.0 }, if in_country { style::ACCENT } else { style::BORDER_STRONG });
        let dot = self.countries[self.chosen()].1;
        draw_circle(chip.x + 18.0, chip.center().y, 5.0, dot);
        let text = fit(style, &self.country, 15, Weight::Regular, chip.w - 18.0 - 14.0 - 34.0);
        style.text_mid(&text, chip.x + 32.0, chip.center().y, 15, Weight::Regular, style::TEXT);
        let (cx, cy) = (chip.right() - 20.0, chip.center().y);
        if self.open {
            draw_triangle(vec2(cx - 5.0, cy + 3.0), vec2(cx + 5.0, cy + 3.0), vec2(cx, cy - 3.0), style::TEXT_MUTED);
        } else {
            draw_triangle(vec2(cx - 5.0, cy - 3.0), vec2(cx + 5.0, cy - 3.0), vec2(cx, cy + 3.0), style::TEXT_MUTED);
        }

        // Save, which a name that can't be used turns off, and the cross that puts the bar away.
        let can_save = checked.is_ok();
        let over_save = can_save && save.contains(mouse) && !over_list;
        style::rounded_rect(save, 10.0, if !can_save { Color::new(1.0, 1.0, 1.0, 0.06) } else if over_save { style::ACCENT_HOVER } else { style::ACCENT });
        draw_check(save.center(), if can_save { WHITE } else { style::TEXT_MUTED });
        let over_cancel = cancel.contains(mouse) && !over_list;
        style::rounded_rect(cancel, 10.0, if over_cancel { style::BORDER_STRONG } else { style::HOVER });
        draw_cross(cancel.center(), style::TEXT);
        if clicked && over_cancel {
            self.cancelled = true;
            return None;
        }

        // The list goes over everything else.
        if let Some(list) = list {
            style::card(list, 10.0, style::SURFACE);
            style::rounded_rect_lines(list, 10.0, 1.0, style::BORDER_STRONG);
            for row in 0..rows {
                let place = first + row;
                let rect = Rect::new(list.x + 6.0, list.y + 6.0 + row as f32 * ROW, list.w - 12.0, ROW);
                if self.highlight == Some(place) {
                    style::rounded_rect(rect, 7.0, style::ACCENT_SOFT);
                } else if rect.contains(mouse) {
                    style::rounded_rect(rect, 7.0, style::HOVER);
                }
                let (name, color) = &self.countries[place];
                draw_circle(rect.x + 14.0, rect.center().y, 5.0, *color);
                style.text_mid(name, rect.x + 28.0, rect.center().y, 15, Weight::Regular, style::TEXT);
            }
        }

        let enter = is_key_pressed(KeyCode::Enter) || is_key_pressed(KeyCode::KpEnter);
        if enter && self.open {
            // Enter on a chosen row picks it, and doesn't also save.
            if let Some(h) = self.highlight {
                self.pick(h);
                return None;
            }
        }
        if (over_save && clicked) || (enter && can_save) {
            return checked.ok().map(|name| vec![name, self.country.clone()]);
        }
        if let (true, Err(message)) = (enter, checked) {
            self.error = Some(message);
        }
        None
    }

    /// Typing, Backspace, Tab between the name and the country, and the arrow keys through the list.
    fn type_in(&mut self) {
        let (down, up, tab) = (is_key_pressed(KeyCode::Down), is_key_pressed(KeyCode::Up), is_key_pressed(KeyCode::Tab));
        if tab {
            self.focus = if self.focus == Focus::Name { Focus::Country } else { Focus::Name };
            self.open = false;
            self.highlight = None;
        }
        if self.focus == Focus::Country {
            if (down || up) && !self.open {
                self.open = true;
                self.highlight = Some(self.chosen());
            } else if down {
                self.highlight = Some(self.highlight.map_or(0, |h| h + 1).min(self.countries.len() - 1));
            } else if up {
                self.highlight = Some(self.highlight.map_or(0, |h| h.saturating_sub(1)));
            }
            return;
        }
        let mut changed = false;
        while let Some(c) = get_char_pressed() {
            if text::is_text_char(c) && self.name.chars().count() < region_name::MAX_NAME_CHARS {
                self.name.push(c);
                changed = true;
            }
        }
        if is_key_down(KeyCode::Backspace) {
            let before = self.backspace_held;
            self.backspace_held += get_frame_time();
            let presses = |held: f32| if held < REPEAT_DELAY { 0 } else { 1 + ((held - REPEAT_DELAY) / REPEAT_EVERY) as u32 };
            let deletes = if before == 0.0 { 1 } else { presses(self.backspace_held) - presses(before) };
            for _ in 0..deletes {
                self.name.pop();
            }
            changed = true;
        } else {
            self.backspace_held = 0.0;
        }
        if changed {
            self.error = None;
        }
    }
}

/// Draws a tick centered on `c`.
fn draw_check(c: Vec2, color: Color) {
    draw_line(c.x - 7.0, c.y, c.x - 2.0, c.y + 5.0, 2.5, color);
    draw_line(c.x - 2.0, c.y + 5.0, c.x + 8.0, c.y - 6.0, 2.5, color);
}

/// Draws a cross centered on `c`.
fn draw_cross(c: Vec2, color: Color) {
    draw_line(c.x - 6.0, c.y - 6.0, c.x + 6.0, c.y + 6.0, 2.5, color);
    draw_line(c.x - 6.0, c.y + 6.0, c.x + 6.0, c.y - 6.0, 2.5, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar_of(owner: &str) -> RegionBar {
        RegionBar::new("Tux County", "land", owner, vec![("Aldoria".to_owned(), RED), ("Brevon".to_owned(), BLUE)], None)
    }

    #[test]
    fn a_region_with_no_owner_starts_on_no_country_and_the_countries_follow_it() {
        let bar = bar_of("");
        assert_eq!(bar.country, NO_COUNTRY);
        assert_eq!(bar.countries.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), [NO_COUNTRY, "Aldoria", "Brevon"]);
        assert_eq!(bar.chosen(), 0);
        assert_eq!(bar_of("Brevon").chosen(), 2);
    }

    #[test]
    fn picking_a_country_chooses_it_and_closes_the_list() {
        let mut bar = bar_of("");
        bar.open = true;
        bar.highlight = Some(1);
        bar.pick(1);
        assert_eq!((bar.country.as_str(), bar.open, bar.highlight), ("Aldoria", false, None));
        assert!(!bar.close_dropdown(), "the list was already shut");
        bar.open = true;
        assert!(bar.close_dropdown() && !bar.open);
    }

    #[test]
    fn the_name_is_tidied_and_may_be_blank_for_none() {
        assert_eq!(region_name::clean_name("  The   Marches ").unwrap(), "The Marches");
        assert_eq!(region_name::clean_name("   ").unwrap(), "", "blank means no name");
        assert!(region_name::clean_name("Bad!").is_err());
    }
}
