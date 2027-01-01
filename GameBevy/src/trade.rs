//! Trade between countries. Each of the two gives the other some of its coins and resources, and
//! has what it gets at once, wherever it is. `trade_dialog.rs` is where the player does that. They
//! lead all countries, so nobody has to agree.

use crate::{
    day::Day,
    ids::CountryId,
    news::{Event, News},
    stock::Stock,
};

impl Day {
    /// The player's country gives something to another one, and gets something for it. One of the
    /// two can be nothing, and then the other one is a gift.
    pub fn trade(&mut self, with: CountryId, gives: Stock, gets: Stock) -> Result<(), String> {
        const NO_COUNTRY: &str = "There is no such country.";
        let index_of = |id| self.countries.iter().position(|it| Some(it.id) == id);
        let ours = index_of(self.player).ok_or(NO_COUNTRY)?;
        let theirs = index_of(Some(with)).ok_or(NO_COUNTRY)?;
        if ours == theirs {
            return Err("A country can't trade with itself.".into());
        }
        if gives.is_nothing() && gets.is_nothing() {
            return Err("Say first what the countries give each other.".into());
        }
        // Both pay before anybody gets something, so nobody can give what they don't have yet.
        let left = |index: usize, cost: &Stock| {
            let country = &self.countries[index];
            let mut stock = country.stock;
            stock.pay(cost, &country.name).map(|()| stock)
        };
        let [we_keep, they_keep] = [left(ours, &gives)?, left(theirs, &gets)?];
        self.countries[ours].stock = we_keep.plus(&gets);
        self.countries[theirs].stock = they_keep.plus(&gives);
        let news = News::new(self.player, Event::Traded { with, gives, gets });
        self.newsreel.push(news.about(with));
        Ok(())
    }
}

/// What a trade is, for the newsreel and for the player before they do it.
pub fn in_words(country: &str, other: &str, gives: &Stock, gets: &Stock) -> String {
    match (gives.is_nothing(), gets.is_nothing()) {
        (true, true) => format!("{country} and {other} give each other nothing"),
        (false, true) => format!("{country} gives {other} {}", gives.in_words()),
        (true, false) => format!("{other} gives {country} {}", gets.in_words()),
        (false, false) => format!(
            "{country} gives {other} {} for {}",
            gives.in_words(),
            gets.in_words()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{colors::CountryColor, day::tests::founded};

    /// A day with two countries. The player leads the first.
    fn two_countries() -> (Day, [CountryId; 2]) {
        let mut day = founded();
        day.found_country("Borduria", CountryColor::ALL[1]).unwrap();
        let ids = [0, 1].map(|it| day.countries[it].id);
        day.choose_country(ids[0]).unwrap();
        for country in &mut day.countries {
            country.stock = Stock::filled(100);
        }
        (day, ids)
    }

    fn iron(iron: u64) -> Stock {
        Stock {
            iron,
            ..Stock::NOTHING
        }
    }

    fn coins(coin: u64) -> Stock {
        Stock {
            coin,
            ..Stock::NOTHING
        }
    }

    #[test]
    fn countries_trade_resources_and_coins() {
        let (mut day, [_, borduria]) = two_countries();
        day.trade(borduria, iron(40), coins(100)).unwrap();
        let has = |day: &Day, index: usize| {
            let stock = day.countries[index].stock;
            (stock.coin, stock.iron, stock.wood)
        };
        assert_eq!(has(&day, 0), (200, 60, 100));
        assert_eq!(has(&day, 1), (0, 140, 100));
        let news = day.newsreel.last().unwrap();
        let expected = "Aldoria gives Borduria 40 iron for 100 coins";
        assert_eq!(news.headline(&day), expected);
        let json = serde_json::to_string(news).unwrap();
        assert_eq!(serde_json::from_str::<News>(&json).unwrap(), *news);

        // Nothing has to come back.
        day.trade(borduria, coins(1), Stock::NOTHING).unwrap();
        day.trade(borduria, Stock::NOTHING, iron(5)).unwrap();
        assert_eq!(has(&day, 0), (199, 65, 100));
        let last = day.newsreel.iter().rev().take(2);
        let words: Vec<_> = last.map(|it| it.headline(&day)).collect();
        let expected = [
            "Borduria gives Aldoria 5 iron",
            "Aldoria gives Borduria 1 coin",
        ];
        assert_eq!(words, expected);
    }

    #[test]
    fn nobody_trades_what_they_do_not_have() {
        let (mut day, [aldoria, borduria]) = two_countries();
        let before = day.clone();
        let error = day.trade(borduria, iron(101), coins(1)).unwrap_err();
        assert!(
            error.starts_with("Aldoria doesn't have enough iron"),
            "{error}"
        );
        let error = day.trade(borduria, iron(1), coins(101)).unwrap_err();
        assert!(
            error.starts_with("Borduria doesn't have enough coins"),
            "{error}"
        );
        // What a country gets is no help with what it gives.
        assert!(day.trade(borduria, iron(150), iron(60)).is_err());
        assert!(day.trade(borduria, Stock::NOTHING, Stock::NOTHING).is_err());
        assert!(day.trade(aldoria, iron(1), coins(1)).is_err());
        assert!(day.trade(CountryId::new(), iron(1), coins(1)).is_err());
        assert_eq!(day, before);
    }
}
