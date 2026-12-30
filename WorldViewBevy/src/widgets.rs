//! The look of the menus: colors, text, bars, panels, buttons, switches, fields and sliders.

use bevy::{
    asset::uuid_handle,
    input_focus::{
        InputFocus, InputFocusVisible,
        tab_navigation::{TabGroup, TabIndex, TabNavigationPlugin},
    },
    picking::hover::Hovered,
    prelude::*,
    text::{EditableText, EditableTextFilter, LineBreak, TextCursorStyle},
    ui::{Checked, InteractionDisabled, Pressed, RelativeCursorPosition},
    ui_widgets::{
        Button, Checkbox, ScrollArea, SelectAllOnFocus, Slider, SliderPrecision, SliderRange,
        SliderStep, SliderThumb, SliderValue, TextInput, TrackClick,
    },
};

/// The background of everything that floats over the map.
pub const INK: Color = Color::srgba(0.055, 0.08, 0.13, 0.95);
/// Thin borders on that background.
pub const LINE: Color = Color::srgba(1.0, 1.0, 1.0, 0.13);
pub const PAPER: Color = Color::srgb(0.93, 0.91, 0.86);
pub const MUTED: Color = Color::srgb(0.58, 0.63, 0.71);
pub const BRASS: Color = Color::srgb(0.89, 0.71, 0.4);
pub const WARNING: Color = Color::srgb(0.93, 0.5, 0.42);
/// Light that the player should notice.
const YELLOW: Color = Color::srgb(1.0, 0.8, 0.25);
/// Something that runs well, or is on.
pub const GREEN: Color = Color::srgb(0.494, 0.784, 0.525);
/// Hollows in the background, such as number fields.
const WELL: Color = Color::srgba(0.0, 0.0, 0.0, 0.35);

/// How far an inner glow reaches, in window pixels.
const GLOW: u32 = 9;

/// Space between the edges of the window and what floats over the map, in window pixels.
pub const GAP: f32 = 16.0;

/// Width and height of the round part of a slider, in window pixels.
const THUMB: f32 = 12.0;

const BOLD: Handle<Font> = uuid_handle!("6d0f3f0e-3a52-4a43-9a0b-9d1f7f0f6a11");

pub struct WidgetsPlugin;

impl Plugin for WidgetsPlugin {
    fn build(&self, app: &mut App) {
        let regular = include_bytes!("../assets/fonts/FiraSans-Regular.ttf").to_vec();
        let bold = include_bytes!("../assets/fonts/FiraSans-Bold.ttf").to_vec();
        let mut fonts = app.world_mut().resource_mut::<Assets<Font>>();
        // The first one replaces Bevy's default font.
        for (id, data) in [(AssetId::default(), regular), (BOLD.id(), bold)] {
            fonts
                .insert(id, Font::from_bytes(data))
                .expect("both ids are always valid");
        }
        app.add_plugins(TabNavigationPlugin).add_systems(
            PostUpdate,
            (
                color_buttons,
                show_switches,
                color_fields,
                show_examples,
                outline_focus,
            ),
        );
    }
}

/// Something that lies on top of the map. The mouse doesn't reach the map through it.
#[derive(Component, Default)]
#[require(RelativeCursorPosition)]
pub struct CoversMap;

/// Something that covers the whole window, such as a question. Until it is gone, keys do nothing
/// to what is behind it.
#[derive(Component, Default)]
#[require(CoversMap)]
pub struct Modal;

/// A bar along the top of the window. The whole map fits below it.
#[derive(Component)]
#[require(CoversMap)]
pub struct Header;

/// A bar along the bottom of the window. The whole map fits above it, and so does the minimap.
#[derive(Component)]
#[require(CoversMap)]
pub struct Footer;

/// How high a header or a footer is, in window pixels.
pub fn bar_height(node: &Node) -> f32 {
    match node.height {
        Val::Px(height) if node.display != Display::None => height,
        _ => 0.0,
    }
}

/// An empty header. What is in it belongs in its children, from left to right.
pub fn header(height: f32) -> impl Bundle {
    let place = Node {
        top: px(0),
        border: UiRect::bottom(px(1)),
        ..default()
    };
    // Often, there is bright sky behind it.
    (Header, bar(height, place, 0.86))
}

/// An empty footer. What is in it belongs in its children, from left to right.
pub fn footer(height: f32) -> impl Bundle {
    let place = Node {
        bottom: px(0),
        border: UiRect::top(px(1)),
        ..default()
    };
    (Footer, bar(height, place, 0.7))
}

/// A bar that is as wide as the window. The map shows through it a bit.
fn bar(height: f32, place: Node, alpha: f32) -> impl Bundle {
    (
        TabGroup::new(0),
        Node {
            position_type: PositionType::Absolute,
            left: px(0),
            right: px(0),
            height: px(height),
            align_items: AlignItems::Center,
            column_gap: px(8),
            padding: UiRect::horizontal(px(6)),
            ..place
        },
        BackgroundColor(INK.with_alpha(alpha)),
        BorderColor::all(LINE.with_alpha(0.08)),
    )
}

/// A small round box, such as those in the footer. What is in it belongs in its children.
pub fn pill() -> impl Bundle {
    (
        Node {
            align_items: AlignItems::Center,
            // In a narrow window, it can get smaller than what is in it.
            min_width: px(0),
            column_gap: px(7),
            padding: UiRect::axes(px(11), px(5)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(INK),
        BorderColor::all(LINE),
    )
}

/// A pill that is a button, and opens a menu.
pub fn pill_button() -> impl Bundle {
    (
        Button,
        Look::Menu,
        Hovered::default(),
        TabIndex(0),
        pill(),
        focus_ring(),
    )
}

/// Light that comes in from the edges of a pill. It belongs in the children of that, before
/// everything else, and it is hidden until the program displays it.
pub fn inner_glow() -> impl Bundle {
    let whole = || Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(0),
        top: px(0),
        bottom: px(0),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let hidden = Node {
        display: Display::None,
        ..whole()
    };
    // How bright it is at a distance from the edge. It falls quickly at first and then slowly, so
    // nobody can see where it ends.
    let light = |distance: u32| 0.5 * (1.0 - distance as f32 / GLOW as f32).powi(3);
    // All layers begin at the edge, and each adds what the next wider one is still missing there.
    let layers = move |layers: &mut ChildSpawner| {
        for width in 1..=GLOW {
            let layer = Node {
                border: UiRect::all(px(width)),
                ..whole()
            };
            let color = BorderColor::all(YELLOW.with_alpha(light(width - 1) - light(width)));
            layers.spawn((layer, color, Pickable::IGNORE));
        }
    };
    (hidden, Pickable::IGNORE, Children::spawn(SpawnWith(layers)))
}

/// The small light at the left end of a pill. The program sets its color.
pub fn light() -> impl Bundle {
    (
        Node {
            width: px(6),
            height: px(6),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(MUTED),
    )
}

/// The box around a small menu. It is above a button in the footer, and has the same parent, which
/// has to be as high as the footer. It is hidden until the program shows it.
pub fn popup() -> impl Bundle {
    popup_at(Node {
        left: px(0),
        bottom: percent(100),
        margin: UiRect::bottom(px(8)),
        min_width: px(220),
        padding: UiRect::all(px(5)),
        ..default()
    })
}

/// Marks a layer of the window that belongs to the map, rather than to what is over it. An app that
/// does something to the map as a whole can draw such layers with it.
#[derive(Component)]
pub struct WithTheMap;

/// The same for a button in the header. It is centered below that, and never higher than this.
pub fn popup_below(width: f32, highest: Val) -> impl Bundle {
    popup_at(Node {
        left: percent(50),
        top: percent(100),
        margin: UiRect {
            left: px(-width / 2.0),
            top: px(8),
            ..default()
        },
        min_width: px(width),
        max_width: px(width),
        max_height: highest,
        padding: UiRect::all(px(14)),
        ..default()
    })
}

/// The same for a button at the right end of the header. It ends where the button does, and scrolls
/// when it would be higher than this.
pub fn popup_below_end(width: f32, highest: Val) -> impl Bundle {
    let popup = popup_at(Node {
        right: px(0),
        top: percent(100),
        margin: UiRect::top(px(8)),
        min_width: px(width),
        max_width: px(width),
        max_height: highest,
        padding: UiRect::axes(px(14), px(9)),
        overflow: Overflow::scroll_y(),
        ..default()
    });
    (ScrollArea, popup)
}

fn popup_at(place: Node) -> impl Bundle {
    (
        CoversMap,
        // It has no width of its own, because the map doesn't have to stay clear of it.
        Node {
            display: Display::None,
            position_type: PositionType::Absolute,
            flex_direction: FlexDirection::Column,
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(11)),
            ..place
        },
        Visibility::Hidden,
        BackgroundColor(INK),
        BorderColor::all(LINE),
        shadow(),
    )
}

pub fn text(content: impl Into<String>, size: f32, color: Color) -> (Text, TextFont, TextColor) {
    (
        Text::new(content),
        TextFont::from_font_size(size),
        TextColor(color),
    )
}

pub fn bold(content: impl Into<String>, size: f32, color: Color) -> (Text, TextFont, TextColor) {
    let (content, font, color) = text(content, size, color);
    (content, font.with_font(BOLD), color)
}

pub fn shadow() -> BoxShadow {
    let color = Color::BLACK.with_alpha(0.45);
    BoxShadow::new(color, px(0), px(6), px(0), px(18))
}

/// The box around the contents of a menu. It scrolls when the window is too low for it.
pub fn panel(width: f32) -> impl Bundle {
    (
        CoversMap,
        TabGroup::new(1),
        ScrollArea,
        Node {
            width: px(width),
            min_height: px(0),
            flex_direction: FlexDirection::Column,
            row_gap: px(4),
            padding: UiRect::all(px(16)),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(11)),
            overflow: Overflow::scroll_y(),
            ..default()
        },
        BackgroundColor(INK),
        BorderColor::all(LINE),
        shadow(),
    )
}

/// A column that scrolls when what is in it is higher than this.
pub fn scroll_area(height: f32) -> impl Bundle {
    (
        ScrollArea,
        Node {
            max_height: px(height),
            flex_direction: FlexDirection::Column,
            overflow: Overflow::scroll_y(),
            ..default()
        },
    )
}

/// A row in a panel, with a label on the left and something else next to it.
pub fn row(height: f32) -> Node {
    Node {
        height: px(height),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        justify_content: JustifyContent::SpaceBetween,
        column_gap: px(10),
        ..default()
    }
}

/// A line of text or buttons in a panel, with some space above it.
pub fn below(space: f32) -> Node {
    Node {
        flex_shrink: 0.0,
        margin: UiRect::top(px(space)),
        column_gap: px(8),
        ..default()
    }
}

/// The ring around a widget that the keyboard acts on. See `outline_focus`.
pub fn focus_ring() -> Outline {
    Outline::new(px(1.5), px(2), Color::NONE)
}

/// The style of a button.
#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// Opens a menu.
    Menu,
    /// The main thing to do in a menu.
    Primary,
    /// Takes something away that doesn't come back.
    Danger,
    /// Anything else to do in a menu.
    Quiet,
    /// One of the options in a row of `options`.
    Option,
    /// A row in a small menu or in a list.
    Row,
}

/// Marks a button that is lit, because its menu is open or its option is in use.
#[derive(Component)]
pub struct Lit;

/// A menu button that the player should notice, because there is something in the way. It has a
/// yellow edge, even if nobody can click on it, and its `inner_glow` can be there too.
#[derive(Component)]
pub struct Warned;

/// A button without anything on it. Its contents belong in its children.
pub fn button(look: Look) -> impl Bundle {
    let (padding, radius) = match look {
        Look::Menu => (UiRect::axes(px(14), px(9)), px(9)),
        Look::Primary | Look::Danger | Look::Quiet => (UiRect::axes(px(14), px(8)), px(7)),
        Look::Option => (UiRect::axes(px(8), px(5)), px(5)),
        Look::Row => (UiRect::axes(px(8), px(6)), px(6)),
    };
    (
        Button,
        look,
        Hovered::default(),
        TabIndex(0),
        Node {
            // Options share the width of their row.
            flex_grow: if look == Look::Option { 1.0 } else { 0.0 },
            flex_basis: if look == Look::Option { px(0) } else { auto() },
            padding,
            column_gap: px(if look == Look::Option { 7 } else { 10 }),
            align_items: AlignItems::Center,
            justify_content: match look {
                Look::Row => JustifyContent::Start,
                _ => JustifyContent::Center,
            },
            // Otherwise rows would get lower instead of scrolling.
            flex_shrink: if look == Look::Row { 0.0 } else { 1.0 },
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(radius),
            ..default()
        },
        BackgroundColor(INK),
        BorderColor::all(LINE),
        focus_ring(),
    )
}

/// The box around a row of buttons of which exactly one is chosen.
pub fn options() -> impl Bundle {
    (
        Node {
            flex_grow: 1.0,
            flex_shrink: 0.0,
            padding: UiRect::all(px(3)),
            column_gap: px(3),
            border_radius: BorderRadius::all(px(8)),
            ..default()
        },
        BackgroundColor(WELL),
    )
}

/// A dot in the color of something on the map.
pub fn swatch(color: Color) -> impl Bundle {
    (
        Node {
            width: px(10),
            height: px(10),
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::MAX,
            ..default()
        },
        BackgroundColor(color),
        BorderColor::all(PAPER.with_alpha(0.45)),
    )
}

/// The small arrow on a menu button. It points to where the menu is going to be, or the other way
/// while the menu is open.
#[derive(Component)]
pub struct Chevron {
    opens_up: bool,
}

/// For a menu below the button.
pub fn chevron() -> impl Bundle {
    chevron_for(false)
}

/// For a menu above the button.
pub fn chevron_up() -> impl Bundle {
    chevron_for(true)
}

fn chevron_for(opens_up: bool) -> impl Bundle {
    (
        Chevron { opens_up },
        // Two sides of a square that is turned onto its corner.
        Node {
            width: px(7),
            height: px(7),
            flex_shrink: 0.0,
            border: UiRect {
                right: px(1.5),
                bottom: px(1.5),
                ..default()
            },
            ..default()
        },
        BorderColor::all(PAPER),
        UiTransform::default(),
    )
}

fn color_buttons(
    mut buttons: Query<(
        &Look,
        &Hovered,
        Has<Pressed>,
        Has<InteractionDisabled>,
        Has<Lit>,
        Has<Warned>,
        &mut BackgroundColor,
        &mut BorderColor,
        &Children,
    )>,
    mut captions: Query<&mut TextColor>,
    mut chevrons: Query<(&Chevron, &mut BorderColor, &mut UiTransform), Without<Look>>,
) {
    for (look, hovered, pressed, disabled, lit, warned, mut background, mut border, children) in
        &mut buttons
    {
        let hovered = hovered.get();
        let (fill, edge, content) = match look {
            Look::Primary | Look::Danger if disabled => {
                (MUTED.with_alpha(0.12), Color::NONE, MUTED)
            }
            Look::Primary if pressed => (BRASS.darker(0.12), BRASS.darker(0.12), INK),
            Look::Primary if hovered => (BRASS.lighter(0.08), BRASS.lighter(0.08), INK),
            Look::Primary => (BRASS, BRASS, INK),
            Look::Danger if pressed => (WARNING.darker(0.12), WARNING.darker(0.12), INK),
            Look::Danger if hovered => (WARNING.lighter(0.08), WARNING.lighter(0.08), INK),
            Look::Danger => (WARNING, WARNING, INK),
            Look::Quiet if disabled => (
                MUTED.with_alpha(0.06),
                LINE.with_alpha(0.06),
                MUTED.with_alpha(0.5),
            ),
            Look::Quiet if lit => (MUTED.with_alpha(0.22), BRASS, PAPER),
            Look::Quiet if pressed => (MUTED.with_alpha(0.05), LINE, PAPER),
            Look::Quiet if hovered => (MUTED.with_alpha(0.22), LINE, PAPER),
            Look::Quiet => (MUTED.with_alpha(0.12), LINE, PAPER),
            Look::Menu if warned && hovered => (INK.lighter(0.06), BRASS, PAPER),
            Look::Menu if warned => (INK, BRASS, PAPER),
            Look::Menu if disabled => (INK.with_alpha(0.6), LINE, MUTED.with_alpha(0.55)),
            Look::Option if lit => (MUTED.with_alpha(0.28), LINE, PAPER),
            Look::Option if hovered => (MUTED.with_alpha(0.1), Color::NONE, PAPER),
            Look::Option => (Color::NONE, Color::NONE, MUTED),
            Look::Row if lit => (MUTED.with_alpha(0.24), LINE, PAPER),
            Look::Row if hovered => (MUTED.with_alpha(0.14), Color::NONE, PAPER),
            Look::Row => (Color::NONE, Color::NONE, PAPER),
            Look::Menu if lit => (INK, BRASS, BRASS),
            Look::Menu if hovered => (INK.lighter(0.06), LINE.with_alpha(0.3), PAPER),
            Look::Menu => (INK, LINE, PAPER),
        };
        background.set_if_neq(BackgroundColor(fill));
        border.set_if_neq(BorderColor::all(edge));
        for child in children {
            if let Ok(mut caption) = captions.get_mut(*child) {
                caption.set_if_neq(TextColor(content));
            }
            if let Ok((chevron, mut stroke, mut transform)) = chevrons.get_mut(*child) {
                stroke.set_if_neq(BorderColor::all(content));
                // Nudged, because the drawn corner is off to one side of the square.
                let (degrees, nudge) = match lit == chevron.opens_up {
                    true => (45.0, -2.0),
                    false => (225.0, 2.0),
                };
                transform.set_if_neq(UiTransform {
                    rotation: Rot2::degrees(degrees),
                    translation: Val2::px(0.0, nudge),
                    ..default()
                });
            }
        }
    }
}

/// The part of a switch that shows whether it is on.
#[derive(Component)]
struct Track;

/// A row that turns something on or off. The `key` does the same. It is on while it is `Checked`,
/// which the program decides.
pub fn switch(name: impl Into<String>, key: impl Into<String>) -> impl Bundle {
    switch_for(text(name, 13.0, PAPER), key)
}

/// The same with a name that can look different.
pub fn switch_for(name: impl Bundle, key: impl Into<String>) -> impl Bundle {
    let row = Node {
        align_items: AlignItems::Center,
        column_gap: px(8),
        padding: UiRect::axes(px(9), px(7)),
        border_radius: BorderRadius::all(px(6)),
        ..default()
    };
    let key = key.into();
    let cap = Node {
        // There may be no key.
        display: if key.is_empty() {
            Display::None
        } else {
            Display::Flex
        },
        padding: UiRect::axes(px(5), px(1)),
        border: UiRect::all(px(1)),
        border_radius: BorderRadius::all(px(4)),
        ..default()
    };
    let track = Node {
        width: px(26),
        height: px(14),
        // On the right side, however long the name is.
        margin: UiRect::left(auto()),
        padding: UiRect::all(px(2)),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let knob = Node {
        width: px(10),
        height: px(10),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    (
        Checkbox,
        Hovered::default(),
        TabIndex(0),
        row,
        BackgroundColor(Color::NONE),
        focus_ring(),
        children![
            name,
            (
                cap,
                BorderColor::all(LINE),
                children![text(key, 10.0, MUTED)]
            ),
            (
                Track,
                track,
                BackgroundColor(MUTED),
                children![(knob, BackgroundColor(PAPER))],
            ),
        ],
    )
}

fn show_switches(
    mut switches: Query<(
        &Hovered,
        Has<Checked>,
        Has<InteractionDisabled>,
        &mut BackgroundColor,
        &Children,
    )>,
    mut tracks: Query<(&mut Node, &mut BackgroundColor), (With<Track>, Without<Hovered>)>,
) {
    for (hovered, is_on, is_locked, mut background, children) in &mut switches {
        for child in children {
            let Ok((mut track, mut color)) = tracks.get_mut(*child) else {
                continue;
            };
            let (side, fill) = match is_on {
                true => (JustifyContent::End, GREEN.darker(0.15)),
                false => (JustifyContent::Start, MUTED.with_alpha(0.35)),
            };
            if track.justify_content != side {
                track.justify_content = side;
            }
            let fill = match is_locked {
                true => fill.with_alpha(0.4 * fill.alpha()),
                false => fill,
            };
            color.set_if_neq(BackgroundColor(fill));
            background.set_if_neq(BackgroundColor(match hovered.get() && !is_locked {
                true => MUTED.with_alpha(0.14),
                false => Color::NONE,
            }));
        }
    }
}

/// A box to type a whole number into.
pub fn number_field(value: u32, max_digits: usize, width: f32) -> impl Bundle {
    let node = Node {
        width: px(width),
        padding: UiRect::axes(px(9), px(5)),
        ..default()
    };
    (
        SelectAllOnFocus,
        field(
            value.to_string(),
            max_digits,
            |letter| letter.is_ascii_digit(),
            14.0,
            node,
        ),
    )
}

/// What a text field shows while there is nothing in it.
#[derive(Component)]
struct Example;

/// A box to type a line of text into. It is as wide as what it is in, and shows an `example` as
/// long as it is empty. The box around that is its parent, so the field itself gets the `tag`.
pub fn text_field(
    example: impl Into<String>,
    max_letters: usize,
    is_allowed: fn(char) -> bool,
    tag: impl Component,
) -> impl Bundle {
    filled_text_field("", example, max_letters, is_allowed, tag)
}

/// The same with something in it already.
pub fn filled_text_field(
    content: impl Into<String>,
    example: impl Into<String>,
    max_letters: usize,
    is_allowed: fn(char) -> bool,
    tag: impl Component,
) -> impl Bundle {
    const SIZE: f32 = 16.0;
    let padding = UiRect::axes(px(12), px(9));
    let around = Node {
        flex_direction: FlexDirection::Column,
        ..default()
    };
    let on_top = Node {
        position_type: PositionType::Absolute,
        // With the border of the field.
        padding: UiRect::axes(px(13), px(10)),
        ..default()
    };
    (
        around,
        children![
            (
                tag,
                field(
                    content.into(),
                    max_letters,
                    is_allowed,
                    SIZE,
                    Node {
                        padding,
                        ..default()
                    },
                ),
            ),
            (
                Example,
                text(example, SIZE, MUTED.with_alpha(0.55)),
                TextLayout::linebreak(LineBreak::NoWrap),
                on_top,
                Pickable::IGNORE,
            ),
        ],
    )
}

fn field(
    content: String,
    max_letters: usize,
    is_allowed: fn(char) -> bool,
    size: f32,
    node: Node,
) -> impl Bundle {
    (
        TextInput,
        EditableText {
            max_characters: Some(max_letters),
            ..EditableText::new(content)
        },
        EditableTextFilter::new(is_allowed),
        TextFont::from_font_size(size),
        TextColor(PAPER),
        TextCursorStyle {
            color: BRASS,
            selection_color: BRASS.with_alpha(0.35),
            unfocused_selection_color: Color::NONE,
            ..default()
        },
        TabIndex(0),
        Hovered::default(),
        Node {
            border: UiRect::all(px(1)),
            border_radius: BorderRadius::all(px(6)),
            ..node
        },
        BackgroundColor(WELL),
        BorderColor::all(LINE),
    )
}

fn show_examples(
    fields: Query<(&EditableText, &ChildOf), Changed<EditableText>>,
    parents: Query<&Children>,
    mut examples: Query<&mut Visibility, With<Example>>,
) {
    for (field, parent) in &fields {
        let is_empty = field.value().to_string().is_empty();
        for sibling in parents.iter_descendants(parent.parent()) {
            if let Ok(mut visibility) = examples.get_mut(sibling) {
                visibility.set_if_neq(match is_empty {
                    true => Visibility::Inherited,
                    false => Visibility::Hidden,
                });
            }
        }
    }
}

/// The number in a field, unless it is empty or too large.
pub fn number_in(field: &EditableText) -> Option<u32> {
    field.value().to_string().parse().ok()
}

fn color_fields(
    focus: Res<InputFocus>,
    mut fields: Query<(Entity, &Hovered, &mut BorderColor), With<TextInput>>,
) {
    for (field, hovered, mut border) in &mut fields {
        let color = if focus.get() == Some(field) {
            BRASS
        } else if hovered.get() {
            LINE.with_alpha(0.35)
        } else {
            LINE
        };
        border.set_if_neq(BorderColor::all(color));
    }
}

/// The filled part of a slider's rail.
#[derive(Component)]
pub struct Fill;

/// A slider at the start of its range. The slider, its `Fill` and its `SliderThumb` all get
/// the `tag`, so that they can be found and moved when the value changes.
pub fn slider(
    range: SliderRange,
    step: f32,
    decimals: i32,
    tag: impl Component + Copy,
) -> impl Bundle {
    let rail = Node {
        flex_grow: 1.0,
        height: px(4),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    // Narrower than the slider, so that the thumb stays inside at both ends.
    let travel = Node {
        position_type: PositionType::Absolute,
        left: px(0),
        right: px(THUMB),
        height: percent(100),
        align_items: AlignItems::Center,
        ..default()
    };
    let fill = Node {
        height: px(4),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    let thumb = Node {
        position_type: PositionType::Absolute,
        width: px(THUMB),
        height: px(THUMB),
        border_radius: BorderRadius::MAX,
        ..default()
    };
    (
        Slider {
            track_click: TrackClick::Snap,
            ..default()
        },
        SliderValue(range.start()),
        range,
        SliderStep(step),
        SliderPrecision(decimals),
        tag,
        TabIndex(0),
        focus_ring(),
        Node {
            flex_grow: 1.0,
            height: px(18),
            align_items: AlignItems::Center,
            border_radius: BorderRadius::all(px(4)),
            ..default()
        },
        children![
            (rail, BackgroundColor(MUTED.with_alpha(0.2))),
            (
                travel,
                children![
                    (Fill, tag, fill, BackgroundColor(BRASS)),
                    (SliderThumb, tag, thumb, BackgroundColor(PAPER)),
                ],
            ),
        ],
    )
}

/// Rings only show while the keyboard is in use, so clicking doesn't leave them behind.
fn outline_focus(
    focus: Res<InputFocus>,
    visible: Res<InputFocusVisible>,
    mut widgets: Query<(Entity, &mut Outline), With<TabIndex>>,
) {
    for (widget, mut outline) in &mut widgets {
        let color = if visible.0 && focus.get() == Some(widget) {
            BRASS
        } else {
            Color::NONE
        };
        if outline.color != color {
            outline.color = color;
        }
    }
}
