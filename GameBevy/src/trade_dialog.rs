//! Where the country that the player leads trades with another one. A button in the dialog of the
//! countries opens this. The other countries are in a list on the left. On the right, the player
//! types how much of everything the two give each other. `trade.rs` has the rules for it.

use bevy::{
    input::{ButtonState, keyboard::KeyboardInput},
    input_focus::{FocusCause, FocusedInput, InputFocus},
    prelude::*,
    text::{EditableText, LineBreak, TextEdit},
    ui::InteractionDisabled,
    ui_widgets::Activate,
};
use world_view_bevy::widgets::{INK, LINE, Look, MUTED, PAPER, bold, button, number_field, text};

use crate::{
    cards::{Notice, column, spawn_end},
    day::{Country, Day},
    dialogs::{
        Close, CountryRow, ShowDialogs, grouped, light_row, scrolling, spawn_close_button,
        spawn_country_row, spawn_dialog,
    },
    flag::small_flag,
    game::Game,
    ids::CountryId,
    stock::Stock,
    trade,
};

/// How large the dialog is, and how wide the list in it, in window pixels.
const WIDTH: f32 = 860.0;
const HEIGHT: f32 = 720.0;
const LIST_WIDTH: f32 = 216.0;

/// How wide a field is, and the column that it is in. The second one also has room for how much
/// there is.
const FIELD: f32 = 92.0;
const COLUMN: f32 = 206.0;

/// A country can't give more than this at once. It is as much as fits into a field.
const DIGITS: usize = 9;

pub struct TradeDialogPlugin;

impl Plugin for TradeDialogPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(make_trade).add_systems(
            Update,
            (show_partner, show_stocks, show_offer)
                .chain()
                .in_set(ShowDialogs)
                .run_if(any_with_component::<TradeDialog>)
                .run_if(resource_exists::<Game>),
        );
    }
}

#[derive(Component)]
struct TradeDialog {
    with: CountryId,
    /// What the last trade was, until the player types something again.
    done: Option<String>,
}

/// The list of the other countries.
#[derive(Component)]
struct Partners;

/// One of the two countries in a trade.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Side {
    Ours,
    Theirs,
}

impl Side {
    const BOTH: [Self; 2] = [Self::Ours, Self::Theirs];

    fn country<'a>(self, day: &'a Day, dialog: &TradeDialog) -> Option<&'a Country> {
        match self {
            Self::Ours => day.country(),
            Self::Theirs => day.country_by(dialog.with),
        }
    }
}

/// What is above the column of a country.
#[derive(Component)]
struct Top;

/// The field for how much a country gives of something. The number is the place of that in
/// `Stock::amounts`.
#[derive(Component)]
struct Gives(Side, usize);

/// Says how much of it the country has.
#[derive(Component)]
struct Has(Side, usize);

/// Says what the whole trade is.
#[derive(Component)]
struct Offer;

/// The player wants to do it.
#[derive(Event)]
struct MakeTrade;

/// Adds the button that opens this to another dialog, which closes then. There have to be at least
/// two countries.
pub fn spawn_trade_button(row: &mut ChildSpawnerCommands, day: &Day) {
    let mut pill = row.spawn(button(Look::Quiet));
    pill.with_child(text("Trade", 14.0, PAPER)).observe(open);
    if first_partner(day).is_none() {
        pill.insert(InteractionDisabled);
    }
}

fn partners(day: &Day) -> impl Iterator<Item = &Country> {
    let others = day.countries.iter();
    others.filter(|it| Some(it.id) != day.player)
}

fn first_partner(day: &Day) -> Option<CountryId> {
    day.player?;
    partners(day).next().map(|it| it.id)
}

fn open(_: On<Activate>, game: Res<Game>, mut commands: Commands) {
    let day = game.day();
    let Some(with) = first_partner(day) else {
        return;
    };
    commands.trigger(Close);
    let size = Node {
        width: px(WIDTH),
        height: px(HEIGHT),
        max_height: percent(94),
        ..default()
    };
    let dialog = TradeDialog { with, done: None };
    spawn_dialog(&mut commands, dialog, size, |card| {
        spawn_list(card, day);
        let right = Node {
            flex_grow: 1.0,
            flex_basis: px(0),
            min_width: px(0),
            padding: UiRect::all(px(24)),
            ..column(0.0)
        };
        card.spawn(right).observe(use_keys).with_children(|right| {
            spawn_tops(right);
            right.spawn(scrolling(4.0)).with_children(|rows| {
                for (index, (name, _)) in Stock::NOTHING.amounts().into_iter().enumerate() {
                    spawn_goods(rows, index, name);
                }
            });
            let words = Node {
                flex_shrink: 0.0,
                // Two lines of text, so that nothing moves when there is a second one.
                min_height: px(36),
                margin: UiRect::top(px(12)),
                ..default()
            };
            right.spawn((Offer, text("", 13.0, MUTED), words));
            spawn_end(right, |row| {
                spawn_close_button(row);
                row.spawn(button(Look::Primary))
                    .with_child(bold("Make the trade", 14.0, INK))
                    .observe(|_: On<Activate>, mut commands: Commands| {
                        commands.trigger(MakeTrade);
                    });
            });
        });
    });
}

fn spawn_list(card: &mut ChildSpawnerCommands, day: &Day) {
    let left = Node {
        width: px(LIST_WIDTH),
        flex_shrink: 0.0,
        padding: UiRect::axes(px(10), px(20)),
        border: UiRect::right(px(1)),
        border_radius: BorderRadius::left(px(12)),
        ..column(0.0)
    };
    let title = Node {
        margin: UiRect::new(px(9), px(9), px(0), px(10)),
        ..default()
    };
    card.spawn((
        left,
        BackgroundColor(Color::BLACK.with_alpha(0.22)),
        BorderColor::all(LINE.with_alpha(0.07)),
    ))
    .with_children(|left| {
        left.spawn((bold("Trade with", 16.0, PAPER), title));
        left.spawn((Partners, scrolling(3.0)))
            .with_children(|list| {
                for country in partners(day) {
                    spawn_country_row(list, country).observe(choose);
                }
            });
    });
}

/// A row of the table. `name` is what the two columns are about.
fn spawn_table_row(
    parent: &mut ChildSpawnerCommands,
    name: &str,
    mut fill: impl FnMut(&mut ChildSpawnerCommands, Side),
) {
    let row = Node {
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        ..default()
    };
    let first = Node {
        flex_grow: 1.0,
        flex_basis: px(0),
        ..default()
    };
    let node = Node {
        width: px(COLUMN),
        flex_shrink: 0.0,
        align_items: AlignItems::Center,
        column_gap: px(8),
        overflow: Overflow::clip_x(),
        ..default()
    };
    parent.spawn(row).with_children(|row| {
        row.spawn((text(name, 14.0, PAPER), first));
        for side in Side::BOTH {
            row.spawn(node.clone())
                .with_children(|place| fill(place, side));
        }
    });
}

fn spawn_tops(right: &mut ChildSpawnerCommands) {
    let around = Node {
        flex_shrink: 0.0,
        margin: UiRect::bottom(px(12)),
        ..column(0.0)
    };
    right.spawn(around).with_children(|around| {
        spawn_table_row(around, "", |place, side| {
            let node = Node {
                align_items: AlignItems::Center,
                column_gap: px(8),
                ..default()
            };
            place.spawn((Top, side, node));
        });
    });
}

fn spawn_goods(rows: &mut ChildSpawnerCommands, index: usize, name: &str) {
    spawn_table_row(rows, name, |place, side| {
        place.spawn((Gives(side, index), number_field(0, DIGITS, FIELD)));
        let line = TextLayout::linebreak(LineBreak::NoWrap);
        place.spawn((Has(side, index), text("", 13.0, MUTED), line));
    });
}

/// From now on, the trade is with this country. What the player has typed stays.
fn choose(
    activate: On<Activate>,
    rows: Query<&CountryRow>,
    mut dialog: Single<&mut TradeDialog>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    if let Ok(CountryRow(id)) = rows.get(activate.event_target()) {
        dialog.with = *id;
        dialog.done = None;
        notice.0.clear();
    }
}

/// Says who the two countries are.
fn show_partner(
    game: Res<Game>,
    dialog: Single<Ref<TradeDialog>>,
    rows: Query<(Entity, &CountryRow)>,
    tops: Query<(Entity, &Side), With<Top>>,
    fields: Query<(Entity, &Gives)>,
    mut focus: ResMut<InputFocus>,
    mut commands: Commands,
) {
    if !dialog.is_changed() && !game.is_changed() {
        return;
    }
    if dialog.is_added() {
        let first = fields
            .iter()
            .find(|it| matches!(it.1, Gives(Side::Ours, 0)));
        if let Some((field, _)) = first {
            focus.set(field, FocusCause::Navigated);
        }
    }
    light_row(&rows, Some(dialog.with), &mut commands);
    for (top, side) in &tops {
        let mut top = commands.entity(top);
        top.despawn_children();
        if let Some(country) = side.country(game.day(), &dialog) {
            let line = TextLayout::linebreak(LineBreak::NoWrap);
            top.with_children(|top| {
                top.spawn(small_flag(country.color, 12.0));
                let words = format!("{} gives", country.name);
                top.spawn((bold(words, 14.0, PAPER), line));
            });
        }
    }
}

fn show_stocks(
    game: Res<Game>,
    dialog: Single<Ref<TradeDialog>>,
    mut labels: Query<(&Has, &mut Text)>,
) {
    if !dialog.is_changed() && !game.is_changed() {
        return;
    }
    for (Has(side, index), mut label) in &mut labels {
        let country = side.country(game.day(), &dialog);
        let has = country.map_or(0, |it| it.stock.amounts()[*index].1);
        label.set_if_neq(Text(format!("of {}", grouped(has))));
    }
}

/// What the two countries give, as it is in the fields.
fn typed<'a>(fields: impl Iterator<Item = (&'a Gives, &'a EditableText)>) -> [Stock; 2] {
    let mut stocks = [Stock::NOTHING; 2];
    for (Gives(side, index), field) in fields {
        // There are only digits in it, or nothing.
        let amount = field.value().to_string().parse().unwrap_or(0);
        *stocks[*side as usize].amounts_mut()[*index] = amount;
    }
    stocks
}

fn show_offer(
    game: Res<Game>,
    dialog: Single<&TradeDialog>,
    fields: Query<(&Gives, &EditableText)>,
    offer: Single<&mut Text, With<Offer>>,
) {
    let day = game.day();
    let [gives, gets] = typed(fields.iter());
    let names = Side::BOTH.map(|it| it.country(day, &dialog).map_or("", |it| &it.name));
    let words = match (gives.is_nothing() && gets.is_nothing(), &dialog.done) {
        (true, Some(done)) => format!("Done: {done}."),
        (true, None) => "Type how much each of them gives. It can also be a gift.".into(),
        (false, _) => format!("{}.", trade::in_words(names[0], names[1], &gives, &gets)),
    };
    offer.into_inner().set_if_neq(Text(words));
}

/// The Enter key does the same as the button.
fn use_keys(input: On<FocusedInput<KeyboardInput>>, fields: Query<&Gives>, mut commands: Commands) {
    let key = &input.input;
    let is_enter = matches!(key.key_code, KeyCode::Enter | KeyCode::NumpadEnter);
    let is_typing = fields.contains(input.original_event_target());
    if is_typing && is_enter && key.state == ButtonState::Pressed && !key.repeat {
        commands.trigger(MakeTrade);
    }
}

/// Does it. The dialog stays open for the next one, with nothing in the fields.
fn make_trade(
    _: On<MakeTrade>,
    mut dialog: Single<&mut TradeDialog>,
    mut fields: Query<(&Gives, &mut EditableText)>,
    mut game: ResMut<Game>,
    mut notice: Single<&mut Text, With<Notice>>,
) {
    let [gives, gets] = typed(fields.iter());
    let with = dialog.with;
    if let Err(why) = game.change(|day| day.trade(with, gives, gets)) {
        notice.0 = why;
        return;
    }
    notice.0.clear();
    let day = game.day();
    dialog.done = day.newsreel.last().map(|it| it.headline(day));
    for (_, mut field) in &mut fields {
        field.clear();
        field.queue_edit(TextEdit::Insert("0".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        colors::CountryColor,
        country_dialog::{CountryDialogPlugin, spawn_opener},
        data_folder::tests::Folder,
        dialogs::{
            Opener,
            tests::{click, click_row, find, is_open, lit_rows, words_in},
        },
        founding::tests::{app, day},
        game::tests::founded_game,
    };

    /// The game with this many countries more, and the dialog of the countries open. The player
    /// leads the first country.
    fn trade_app(folder: &Folder, others: &[&str]) -> App {
        let mut game = founded_game(folder);
        game.change(|day| {
            let first = day.player.unwrap();
            for (number, name) in (0..).zip(others) {
                day.found_country(name, CountryColor::numbered(number))?;
            }
            for country in &mut day.countries {
                country.stock = Stock::filled(1_000);
            }
            day.choose_country(first)
        })
        .unwrap();
        drop(game);
        let mut app = app(folder);
        app.add_plugins((CountryDialogPlugin, TradeDialogPlugin));
        let mut commands = app.world_mut().commands();
        let mut header = commands.spawn_empty();
        header.with_children(|header| spawn_opener(header, |_| {}));
        app.update();
        let opener = find::<Opener>(&mut app);
        click(&mut app, opener);
        app
    }

    /// The button with these words on it.
    fn button_with(app: &mut App, words: &str) -> Entity {
        let world = app.world_mut();
        let mut buttons = world.query_filtered::<Entity, With<Look>>();
        let buttons: Vec<_> = buttons.iter(world).collect();
        let mut buttons = buttons.into_iter();
        buttons.find(|it| words_in(app, *it) == [words]).unwrap()
    }

    fn press(app: &mut App, words: &str) {
        let button = button_with(app, words);
        click(app, button);
    }

    fn type_in(app: &mut App, side: Side, what: &str, amount: &str) {
        let amounts = Stock::NOTHING.amounts();
        let index = amounts.iter().position(|it| it.0 == what).unwrap();
        let world = app.world_mut();
        let mut fields = world.query::<(Entity, &Gives)>();
        let mut fields = fields.iter(world);
        let field = fields.find(|it| it.1.0 == side && it.1.1 == index);
        let field = field.unwrap().0;
        world.entity_mut(field).insert(EditableText::new(amount));
        app.update();
    }

    fn says<T: Component>(app: &mut App) -> String {
        let place = find::<T>(app);
        app.world().get::<Text>(place).unwrap().0.clone()
    }

    #[test]
    fn the_player_trades_with_the_country_that_they_choose() {
        let folder = Folder::new("trade-dialog");
        let mut app = trade_app(&folder, &["Borduria", "Syldavia"]);
        press(&mut app, "Trade");
        let ids: Vec<_> = day(&app).countries.iter().map(|it| it.id).collect();
        assert_eq!(lit_rows(&mut app), [ids[1]]);
        let list = find::<Partners>(&mut app);
        assert_eq!(words_in(&mut app, list), ["Borduria", "Syldavia"]);

        type_in(&mut app, Side::Ours, "Iron", "300");
        type_in(&mut app, Side::Theirs, "Coin", "1001");
        click_row(&mut app, ids[2]);
        assert_eq!(lit_rows(&mut app), [ids[2]]);
        let expected = "Aldoria gives Syldavia 300 iron for 1,001 coins.";
        assert_eq!(says::<Offer>(&mut app), expected);
        let before = day(&app).clone();
        press(&mut app, "Make the trade");
        let notice = says::<Notice>(&mut app);
        assert!(notice.starts_with("Syldavia doesn't have enough coins"));
        assert_eq!(*day(&app), before);

        type_in(&mut app, Side::Theirs, "Coin", "1000");
        press(&mut app, "Make the trade");
        assert_eq!(says::<Notice>(&mut app), "");
        let stocks = day(&app).countries.iter().map(|it| it.stock);
        let stocks: Vec<_> = stocks.map(|it| (it.coin, it.iron)).collect();
        assert_eq!(stocks, [(2_000, 700), (1_000, 1_000), (0, 1_300)]);
        assert_eq!(Game::open(&folder.0).unwrap().day(), day(&app));
        let dialog = find::<TradeDialog>(&mut app);
        let words = words_in(&mut app, dialog);
        assert!(words.contains(&"of 2,000".into()) && words.contains(&"of 1,300".into()));
    }

    #[test]
    fn nobody_can_trade_alone() {
        let folder = Folder::new("trade-alone");
        let mut app = trade_app(&folder, &[]);
        let trade = button_with(&mut app, "Trade");
        assert!(app.world().get::<InteractionDisabled>(trade).is_some());
        press(&mut app, "Close");
        assert!(!is_open(&mut app));
    }
}
