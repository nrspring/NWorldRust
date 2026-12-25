# NWorld – Game

The game. It loads the map from `Assets\map.nworld` in `C:\Users\nrspring\OneDrive\Secure\Projects\NWorld` (the map is made with the world editor in `WorldGeneration`, and lives outside the repository) and draws it with `nworld-view`. Pass another file as the first argument to use that instead.

```bash
cargo run --release -p nworld-game
```

| Control | |
|---|---|
| W A S D or arrows | Pan (hold Shift for faster) |
| Q / E | Turn |
| N, or click the compass in the header | Turn the map to look straight down with north at the top (it turns round the short way, from where you are and as far away as you are) |
| Wheel | Zoom |
| Right-drag | Look around and tilt |
| Left-drag | Grab the ground |
| Esc | Close the options, a popup or a selection, or put away a tool (it never quits: close the window for that) |

The game starts with the whole map in view, looking straight down with north at the top.

Everything the game adds to the map, such as roads, cities and units, belongs to the game. `nworld-map` knows nothing about them. The map only answers questions about the ground.

## Header and footer

A **header** along the top of the window shows the player's country, once there is one, and the current day. At the right end of it is a **compass** whose red needle points to north as the camera sees it; **click it (or press N) to reset the view**: the camera turns, smoothly and the short way round, to look **straight down with north at the top of the screen**. It keeps its place and its distance, so only the view turns. North is the top edge of the map as the map file lays it out (z runs from north to south), which is not the way the game used to start: it looked towards the south edge, so the map began upside down to north. Turning or tilting by hand (Q/E, right-drag) stops the reset turn partway. Click the country to see [what it has](#countries-menu), and to switch to another. A **footer** along the bottom holds the frame rate at the left, the keys in the middle (left out when the window is too narrow for them) and the overlays and options buttons at the right. While the mouse is over either, it doesn't move the camera, and a click there doesn't place a city. The newsreel and the save-failed notice sit below the header. The newsreel lists **the newest news on top**. One that is longer than about 22% of the window's height (half of what it used to be) shows as many items as fit, with a note saying how many newer are above or earlier below, and **the mouse wheel over it scrolls** through them an item at a time (it doesn't zoom the map).

## Popups and forms

A popup is closed by its button, Esc, or a click outside it. So is a form that asks for something to be typed, which has a **Cancel** button beside its own (the click outside puts away a list that is showing first). What the game can't go on without, the first country and person and the name of a newborn, has no way to cancel it.

## Renaming

Everything that can be renamed is renamed the same way: **click its name and it turns into a textbox, right where it is**. The old name starts picked out, so typing takes its place (click in the box first to add to it). **Enter, or a click anywhere else, keeps it; Esc gives it up.** If what was typed can't be a name, Enter says why and a click elsewhere keeps the old one.

| What | Where its name is clicked |
|---|---|
| Army, militia, ship | the bar when it is selected, or its popup (the name at the top, or the **Name** row) |
| Fort | its popup (the name at the top, or the **Name** row) |
| Person | the bar when they are selected, or the name at the top of their popup (**Change title** opens a form for their title) |
| Country | its card (the name, or **Rename**), or **Rename** on its line of the countries list |
| River, lake, place | the map, with **Named places** on |

A **region** is still edited in a popup, which gives it an owner too. A city can't be renamed. What is being made (a new country, city or person) is named in a popup that asks for it. The code is in `name_box.rs`.

## Countries menu

Clicking the country in the header opens a card telling about the country you play: its name and color, its **money**, how many **cities** it has and the **population** in them, the **regions** it owns, its **people**, and its **stock of each resource** (see [Resources](#resources)). **Close** it (or click outside it, or press Esc), or click **Switch country** to go on to the popup listing every country, with a filled mark beside the one you play. Esc closes the list too. The alerts panel opens the list directly, at the country an alert is about.

- **Choose** a country by clicking its row (or the arrow keys and Enter). It becomes the player's: new people and cities belong to it, and the header shows it.
- **Rename** (the button on a row) turns the name into a textbox (see [Renaming](#renaming)). Everything that belongs to the country, and the newsreel, follows the rename, because they hold its id. Two countries can't share a name (capitals don't count).
- **The color square** beside a name is the country's color. Every country gets a random one when it is founded (picked to be unlike the others' colors), and clicking the square opens a color picker: a square for how rich and bright, a bar for the hue, and ten ready-made colors. Save color (or Enter) keeps it. The player's color also shows in the header. Colors are saved with the country as a hex code like `"#4f8cff"`.
- **Delete** (the cross on a row) removes a country that has **no cities**, after asking you to confirm. Its people go with it, the regions it owned become unowned, and the newsreel items about it and its people are dropped; if it was the country you play, the first country left is. A country with cities has no cross (give its cities to another country in the city popup first). Deleting the last country brings back the popup that asks you to found one.
- **Add a new country** asks for a name and adds it to the list, and to the newsreel. It doesn't become the player's until it is chosen.

Esc backs out of a rename or add to the list, and then closes the menu; so does a click outside it. Each change is saved as it is made. The country being played is kept in the day's file (`player`) and carries forward; a file without one plays the first country.

## Alerts

Under the newsreel, at the top right, is the alerts panel. It starts **collapsed**, as a bell icon; when there is something to see the bell turns amber and shows how many alerts there are. Click it to open a list, and click the header to collapse it again. **Click an alert** to open the [countries menu](#countries-menu) with the country it is about picked, ready to choose, edit or recolor.

Alerts are worked out from the game as it is, every frame, so they come and go as things change. They are not saved: there is nothing in the day's file for them, and they are never in the newsreel. The alerts so far:

- **A country has no cities**, one for each such country (so the first country has one until its first city is founded).
- **A city is under siege**, one for each besieged city: **"Port Aldor (Aldoria) is under siege and is losing people"**. It lasts until the siege is lifted. A red warning icon flashes over the city on the map, and clicking the alert flies the camera to it.
- **A militia is under siege**, one for each besieged militia: **"Harbour Guard (Aldoria) is under siege and is losing members"**. It is marked over the militia (where it stands now, if it moves) and clicking the alert flies the camera to it. It goes when the siege is lifted or the militia is gone.

They are listed in this order: countries with no cities, besieged cities, besieged militia, then the gatherers that are cut off, the buildings that have broken down and what failed. (Clicking an alert about a country opens the countries menu; the others go to the place.)

New alerts go in `Game/src/alerts.rs`: a variant of `Alert`, found in `Alert::current`, with its text.

## Ending the day

**Click the day** in the header (it lights up when the mouse is over it) to end it and start the next. A popup asks first ("Start the next day?", from day X to day Y). Only a **mouse click on Start day** goes ahead: no key does, so Enter can't end a day by accident. Cancel, a click outside, or Esc gives up. The popup says nothing more than that, and doesn't list the day's rules. Nothing advances the day by itself: it only moves when you confirm.

Going ahead saves the day that ended exactly as it was, writes the next day's file (it starts with the same countries, money, people, cities and region owners, and an empty newsreel), and then makes the new day the one the game is on in the main file, so a game that stops at any point can be opened again. Every day's file is kept. Days count through the calendar: 20 days to a month, 10 months to a year (1-1-20 is followed by 1-2-1, and 1-10-20 by 2-1-1).

## Day rules

When a day ends, the next day starts as a copy of it and then a series of **rules** runs on the new day, one after another in the order they are listed, so a later rule sees what the earlier ones did. The rules are in `Game/src/rules.rs` (`DAY_RULES`); each is a function with a sentence saying what it does (only for people reading the rules: the game doesn't show it). The day that ended is saved before they run and isn't changed by them.

The rules so far (the third, failures, is described under [Failures](#failures), the next-to-last pair, which give the militia their movement points back and pay for them, under [Militia](#militia) and [Militia movement](#militia-movement), and the last pair, which do the same for ships, under [Warships](#warships)):

1. **Income:** each country earns 1 coin for each person living in its cities, the total population of the cities it owns, which is added to its money.
2. **Population:** each city's population changes by a random amount. A city that is **not under siege grows, fast while it is small and more slowly as it fills**: the middle rate, as a percent a day, is 125 over the population to the power 0.8 (about 3% at 100 people, 0.5% at 1,000, 0.08% at 10,000, which is about 3, 5 and 8 people a day), and the day's growth is between half and one and a half times that. From 100 people, left alone, a city has about 1,000 after a year of 200 days, 10,000 after seven or eight years and 100,000 after about fifty. One that **is under siege shrinks by 5 to 10 percent** (each city gets its own random percent, anywhere in the range, not just whole numbers). The result is rounded to a whole number of people and kept between **100 and 100,000**: a city at 100 stays there under siege, and one at 100,000 stops growing. Because this comes after income, a country earns on the people its cities had at the end of the day, not the new ones. A city's size on the map follows its population, so cities that grow or shrink enough are redrawn.

Both rules report in the newsreel of the day they start: **"Aldoria earns 18,642 coins"** for each country that earned something (a country with no cities earns nothing and isn't mentioned), and **"Port Aldor grows by 20 to 1,020"**, **"Port Aldor loses 75 people and falls to 925"** or **"Port Aldor, under siege, loses 75 people and falls to 925"** for each city whose population changed (one that stayed the same, such as a besieged city already at 100, isn't mentioned). Each item is saved with the id of its country or city (`income` and `population_changed`, with the amounts), like the rest of the news.

## Money

Every country has money, in whole coins. It is founded with **5,000 coins** (`STARTING_MONEY` in `country.rs`), and with a little stock to build with (see [Resources](#resources)). It can go below zero (debt, shown in red). It is part of the country in each day's file (`money`), so it carries forward from day to day and every day's file keeps what the country had then, for looking back on.

The **header** shows the money of the country you play, after the day, and the [countries menu](#countries-menu) shows each country's money beside its name. `DaySave::add_money` adds to or takes from a country's money: cities earn it each day, and building and upkeep spend it.

## Resources

Every country also keeps a **stock** of each of the map's resources, in whole units: **wood** (the map's forest), **stone**, **iron**, **copper**, **sulphur** and **oil**. A country is founded with **500 wood, 500 stone and 200 iron** (`STARTING_STOCK`), and none of the rest, which no building takes. Unlike money, a stock can't go below zero: `DaySave::add_resource` refuses to take more than a country has (and says so, naming the country and the resource). The stock is part of the country in each day's file (`stock`, with `wood`, `stone`, `iron`, `copper`, `sulphur` and `oil`), so it carries forward from day to day, and a country saved before this has none.

The **header** shows the stock of the country you play after its money, each as a dot in the resource's color, its name and the amount (dim while it is 0). If the window is too narrow for all six, the last ones are left out. Gatherers add to the stock each day while they have a route to a city, and building and training take from it:

| Gatherer | Costs to build | Provides a day |
| --- | --- | --- |
| Woodcutter, stonecutter | 1,000 coins | 100 wood or stone |
| Sawmill, quarry | not built: **upgrade** a woodcutter or a stonecutter, for 10,000 coins, 1,000 wood, 1,000 stone | 1,000 wood or stone |
| Iron mine | 5,000 coins, 500 wood, 500 stone | 100 iron |
| Copper mine, sulphur pit, oil well | 5,000 coins, 500 wood, 500 stone | 50 copper, sulphur or oil |

**A sawmill and a quarry are upgrades.** The Buildings menu has a woodcutter and a stonecutter (and the mines, the pit and the well), but no sawmill or quarry. Click a woodcutter or a stonecutter, and its popup has an **Upgrade to a sawmill** (or **quarry**) button, with what it costs, or why it can't be done: the building belongs to another country, it has broken down (mend it first), or the country can't pay (coins first, then wood, then stone). The price is that of a sawmill or quarry in full, and the woodcutter's 1,000 coins are not paid back. It stays where it is, and it is in the newsreel: "Aldoria upgrades its woodcutter in Tux County to a sawmill for 10,000 coins, 1,000 wood and 1,000 stone". A sawmill or a quarry, or a mine, a pit or a well, can't be upgraded further.

Nothing uses oil yet.

## Paths

Paths are dirt paths laid over the map, a segment at a time. A **segment** is one of two kinds: from the **center of a region** to the **middle point of one of that region's edges** (the border it shares with a neighbor), or **straight across a region from the middle of one of its edges to the middle of another**, which doesn't go through the center. The center is the sample of the region nearest the average of its samples, so it always lies inside it, and the middle of an edge is the point of the border that is halfway along it. Both are worked out once, when the map loads, by `RegionMap` in `nworld-map` (`region_map.rs`), which stays free of anything that draws.

- **The tool.** The **Paths** button in the footer (left of Overlays) turns the path tool on. Markers then show on the map: **round** ones for centers and **square** ones for edges. At first they are the points of the region under the mouse. Click one to choose it as one end of a segment (it turns blue), and the markers that are left are the ones that can be the other end: after a center, the edges of its region; after an edge, the centers of the two regions it divides (each gives a different segment) **and their other edges** (an edge of either region gives a segment across that region, not through its center). A line shows the segment under the mouse, and clicking the other end builds it. Esc lets go of the end you chose, and Esc again turns the tool off. A click on nothing lets go too. The tool stays on to build more.
- **Where.** Paths go through dry land only (land and mountain regions, not the sea or deep water), and along edges between two such regions.
- **Paths can't cross rivers.** A segment that would have to cross a **river or a lake with no way round it**, or that has an end in the water, can't be built: while the mouse is on its other end the line turns **red** and the prompt says "A path can't cross a river or a lake.", and clicking it builds nothing and costs nothing. A lake that the path can go round is fine (it is drawn going round, below). The map doesn't tell a river from a lake, so both count.
- **Cost.** Each segment costs **10 coins** (either kind), charged to **the country you are playing**. Building one more than once is refused ("There is already a path there"), and a refused path costs nothing. A path is saved the moment it is built.
- **Not enough coin.** When the country you are playing has less than 10 coins, the Paths button is **dimmed and off**, with the reason in red beside it ("Not enough coin (needs 10, has 3)"), and the whole sentence when the mouse is over it. If the money runs out while the tool is on, it switches itself off the same way. A map with no regions has no paths either, and says so.
- **Not owned.** Paths belong to no country, so they don't change when the country you play does, and they carry forward from day to day. They are saved with the day as `paths`: the number of the region the segment is in (`region`), the neighbor whose shared edge it ends on (`neighbor`), and, for a segment across a region, the neighbor whose edge it starts from or ends on as well (`other`, the higher of the two numbers; left out for the kind that starts at the center). Paths saved before there were two kinds load as the first kind.
- **Look.** Each segment is drawn as a ribbon of packed dirt laid on the ground, about 7 m wide with soft edges and a little variation in its brown (`path_view.rs`, which is the game's own drawing, not part of the map's).
- **Never through water.** A segment is a straight line, and where that line would cross a lake, a river, or the sea (the shore of a concave coast), the path is drawn **going round it** instead: the shortest way over dry ground that keeps a few meters off the water, so the path's width stays on land (an A* search over a 6 m grid, pulled tight). Segments are only built when there is a way round (see above), so a new path is always one unbroken line. If there is no way round, which can only happen to a segment saved before this rule, it is drawn up to the water on each side and not over it. What it costs and what is saved don't change: it is still one segment, from the same two points, and the detour is only how it is drawn. Each segment's route is worked out once, when it first shows or when the map loads, not every frame.

## Roads

A **road** is a path made of packed stone. It is built, drawn and saved like a path (the same two kinds of segment, the same water rule, and the same links to the ends of bridges), but it costs **100 coins** a segment, charged to the country you are playing, and it looks different: **wider, in gray stone, with a darker curb along each side and blocks of slightly different shade one after another**, and it lies a little above a path so that it hides one under it.

- **The tool.** The **Roads** button in the footer (between Bridge and Paths) is the same tool as Paths, building roads. Every rule in [Paths](#paths) applies: clicking the ends, Esc, the red line and the message for a segment that would cross water, the markers for bridge ends, and being switched off, dimmed with the reason, when the country you are playing can't pay (here, with less than 100 coins). Only one of the Roads, Paths and Bridge tools is on at a time.
- **Paving a path.** Building a road on a segment that is already a path **replaces the path** (the road is paid for in full, and the path is removed from the data: it is no longer in the day's `paths` or `bridge_links`, so it isn't saved or carried forward). A path can't be built where there is a road ("There is already a road there."), and a road can't be built twice.
- **Saved.** Roads are saved with the day as `roads`, and the roads that start at a bridge's end as `road_links`, in the same form as `paths` and `bridge_links`. They belong to no country and carry forward. Days saved before roads load with none.

## Bridges

A **bridge** is a stone arch that carries a path across a river, which paths can't cross on their own. It costs **1,000 coins**, charged to the country you are playing, and belongs to no country. It is saved with the day as `bridges` (an id and the two ends) and carries forward.

- **The tool.** The **Bridge** button in the footer, left of Paths, turns the bridge tool on. Click dry ground by the water on one side of a river, then dry ground on the other side. A line from the first end to the mouse shows the bridge: **gold** if it can be built there, **red** if it can't, with the reason in the prompt. Esc lets go of the first end, and then turns the tool off. Only one of the Bridge, Roads and Paths tools is on at a time.
- **Where it can go.** Both ends have to be on dry ground (an end clicked on the bank is moved up to 10 m inland, a few meters from the water, so that a path can reach it); the ends can be at most **80 meters** apart; the line between them has to cross at least 3 m of **river or lake**, and **not the sea**; and it can't be a bridge that is already there.
- **Not enough coin.** With less than 1,000 coins the Bridge button is dimmed and off, with the reason in red beside the footer's buttons ("Bridges need 1,000 coins (has 250)") and the whole sentence over the button. If the money runs out while the tool is on, it switches itself off.
- **Look.** A stone arch (`bridge_view.rs`): the roadway rises from the ground at one end to a crown that clears the water by a couple of meters, and comes down at the other, with a low wall along each side and a slab under it, in gray stone with a little variation from block to block.
- **Paths connect to either end.** With the Paths tool on, the end of a bridge is a point you can click, shown as a gray block (it is offered in the region it stands in, with that region's other points). It joins to **the center of the region it is in** or **the middle of one of that region's edges**, as a segment of path that costs the usual **10 coins**. Such a segment can't cross water either. They are saved as `bridge_links` (the bridge, which end, the region and the neighbor). Bridge ends can be linked more than once, one for each place they join to.

## Failures

When a day ends, a rule lets **paths, roads and bridges fail**: each one that hasn't failed already has a random chance of failing on that day, **2% for a path, 0.1% for a road and 0.05% for a bridge** (`PATH_FAILURE`, `ROAD_FAILURE` and `BRIDGE_FAILURE` in `failure.rs`) (a path or road that starts at the end of a bridge counts as a path or a road). A segment that goes both ways, or across a region, is one thing and fails once.

- **What failing means.** The thing stays where it is, but it is **ruined**: a path or road is drawn dark and broken into pieces with gaps between them, and a bridge is darker and has **fallen in at the middle**. It is saved in the day as `failed` (the kind of thing and which one, or the bridge's id) and carries forward, so a ruin stays a ruin from day to day. Nothing uses paths, roads or bridges yet, so nothing else changes.
- **Alerts.** Each thing that failed **when the last day ended** is an alert ("A path has failed", "A road has failed", "A bridge has failed"), after the alerts about countries with no cities, in the order they failed. **The alerts about failures are cleared each time a day ends**, and only what fails on the new day is in them: what failed before stays ruined (and is mended by building it again) but is no longer an alert, and a game opened again starts with none. Alerts about how things stand, such as a country with no cities, last as long as that is so. A thing that is mended while it is an alert stops being one. **Click one to go to the region where it failed**: the camera flies to the middle of that region (for a bridge, the region it stands in). With more alerts than fit under the newsreel, the mouse wheel over the alerts scrolls through them.
- **Mending all at once.** The card of what a country has (the pencil beside the country in the header) shows how many paths and roads are broken in the regions it owns and has a button, "Repair all 9 for 256 coins", that mends them all, paid by that country. It needs the coin for all of them. Bridges, and paths and roads in regions it doesn't own, are not included.
- **Mending.** Build the same thing again and it is mended instead of there being a second one: the Paths and Roads tools take a click on a ruined segment (the prompt says "This path has failed. Click to mend it for 8 coins."), and the Bridge tool takes the same two places, for **three quarters of what it costs new**, each amount rounded up (8 coins for a path, 75 for a road, and 750 coins, 75 wood and 375 stone for a bridge). A bridge that has failed doesn't count as "already there" when planning a new one. A road built over a ruined path replaces it, and the ruin is removed with the path.

**Buildings break down too**, when a day ends. A **woodcutter, stonecutter, small shipyard or small fort** breaks down **as often as a road fails (0.1%)**, and **every other building as often as a bridge (0.05%)**: sawmills, quarries, mines, pits, wells, large shipyards, medium and large forts, barracks, archery ranges and stables. A broken one is still, says "Broken down", and does nothing for its country: a gatherer provides nothing, a shipyard builds no ships and can't be upgraded, a barracks trains nobody, and a fort takes nobody new in and can't be upgraded (those inside stay, and can march out). Open it and press **Mend it** to put it right, for **three quarters of everything it has cost** (for an upgraded one, of the building and the upgrades together), rounded up, paid by the country it belongs to. It stays in the alerts until it is mended or destroyed, not only on the day it broke down. The button for mending paths and roads leaves buildings alone.

## Region names

Every region of the map, land or sea, can have a name. **Regions have no name to begin with**, and a region with no name has no label.

- **Showing them.** Turn on **Region names** in the [overlays menu](#overlays-menu). Each region that has a name is then labeled at its middle, in white text with a dark edge so that it reads over any ground. It is off when the game starts.
- **Claiming a region.** A **double click on a region that no country has** asks whether the country being played should have it (the same question as after a path or a unit goes into one), with or without the overlay, even if it was turned down before. It is the lowest thing a click can be for: anything else under the mouse (a city, a unit, a building, a river or lake, a tool) takes the click first. With **Named places** on and **Region names** off, a click on the ground adds a place instead, so turn that off to claim by double clicking.
- **Naming a region.** With the overlay on, **double click a region that a country has** (not on a city, a unit, a building, a river or lake, and when no tool is on) and a bar comes up over the footer, on one line (`region_bar.rs`): an icon with what kind of ground the region is (land, mountain, shallow water or deep water), a box for its name, the country that has it, a tick to save and a cross to put it away. The box starts with the region's current name, so it works for renaming too. **Leave it blank to take the name away.** The country is a list, opened with a click or the arrow keys, that has *No country* and each country with its color; Tab goes between the name and the country, **Enter saves** and **Esc closes it** without changing anything. A note above the bar says why a region can't be given away, when it can't. The map stays in sight, but is not clicked while the bar is up.
- **Hovering.** With the overlay off, hovering a region shows its name in a label, or "Unnamed Region" if it has none (it is the last thing to show: not when the mouse is over a city, a unit, a building, a river or lake, a resource deposit, or anything else). With it on, there is no hover label, as the names are on the map.
- **Names.** Up to 32 characters: letters, numbers, spaces, hyphens, apostrophes and full stops. Two regions may have the same name. Names are saved the moment you save them.
- **Saved.** The day's file has `region_names`: the region's number and its name, only for regions that have one. Names carry forward from day to day, and days saved before this load with none.

## River and lake names

Rivers and lakes (the **named places**) can be named in the same way as regions, with one overlay for both. **They have no name to begin with**, and one with no name has no label.

- **What a lake and a river are.** The map doesn't record which waters were dug as rivers or lakes, so they are worked out from the water when the game starts. Inland water (above sea level) that is **at least 5 samples (20 m) from any shore** is the heart of a **lake**, and the water out to 8 samples (32 m) from the heart goes with it. The rest of the inland water is **river**, each patch whose samples touch (even across a corner) being one river, so a river with branches is one river, and a river that runs into a lake is a river on each side of it. A river wider than about 40 m is counted as a lake where it is that wide, and a pond smaller than that is a river; that is the price of working it out from the water. Each is numbered by the first sample of its water, which stays the same while the map does.
- **Showing them.** Turn on **Named places** in the [overlays menu](#overlays-menu). Each river or lake that has a name is then labeled on its water, near its middle, in pale blue (rivers) or pale green-blue (lakes) text with a dark edge. It is off when the game starts, and separate from **Region names**.
- **Naming one.** With the overlay on, **click a river or lake** (clicking just beside a thin river counts, more so when the camera is far away; a city or a tool wins) and a textbox for its name comes up, on its label if it has a name and where you clicked if not (see [Renaming](#renaming)). **Leave it blank to take the name away.** A note by the mouse says "Unnamed river" (or "lake") or its name, and that clicking names it. If **Region names** is on too, a click on water is for the river or lake and a double click anywhere else is for the region.
- **Names.** The same as region names: up to 32 characters, and two may share one. Saved the moment you save them.
- **Saved.** The day's file has `river_names` and `lake_names`: the number and the name, only for those that have one. Names carry forward from day to day, and days saved before this load with none.

## Places

Besides rivers and lakes, any spot on the map can be given a label of your own, for things the map doesn't name, such as a strait, a plain, a bay or a range. A place is only a name at a point: it changes nothing else in the game.

- **Showing them.** Places are part of the **Named places** overlay (see [Overlays menu](#overlays-menu)): with it on, each place is written on the map at its point, in pale gold text with a dark edge. There are none to begin with.
- **Adding one.** With **Named places** on, **click the map** anywhere that isn't a city, a river or a lake, or the label of another place (sea included) and a textbox comes up there for its name: type it and press Enter. It needs a name: with none, no place is made. Up to 40 characters: letters, numbers, spaces, hyphens, apostrophes and full stops. If **Region names** is on too, a click on the ground does not add a place (a double click is for naming the region), so turn it off to add places.
- **Changing one.** Click its label and it turns into a textbox (see [Renaming](#renaming)). **Leave the name blank to remove the place.** A place can't be moved: remove it and add it again where you want it.
- **Saved.** The day's file has `places`: a number, the point (`x`, `z`) and the name for each. They carry forward from day to day, and days saved before this load with none.

## Region ownership

Every region of the map can be owned by a country. They all start unowned. The day's file lists the owned ones (`region_owners`: the region's number and the owner's country id), which carries forward with the countries and cities.

- **A city makes its region its country's.** Founding a city claims the region it stands in for the city's country. Each city saves the number of its region.
- **A region with a city in it can't belong to anyone else.** You can't found a city in a region that another country owns (the placing prompt says "That region belongs to Brevon." and the click does nothing), and a region with a city in it can't be handed to another country or made unowned.
- **A militia going into a region that no country has asks to claim it.** When a militia (or an army) of the country being played is sent into a region that is unowned and is not the one it was in, a question comes up: **Claim this region?** (*Claim it* gives the region to the country; *Not now* leaves it, and it isn't asked about again until the game is next run). It is the region where the militia is sent to that counts, not those it marches across, and it is the same question as after a path, a road or a bridge is laid in an unowned region.
- **Gatherers, shipyards and barracks belong to whoever owns their region,** and there is no giving one to another country: only the region changes hands, and they go with it (when a city and its region are given to another country, for one). A country can only build one in a region it already owns: the marker is red, with the reason in the prompt, over a region nobody owns ("Aldoria doesn't own this region: claim it first (Overlays > Region names)") or another country owns ("That region belongs to Brevon."). Claim a region first by switching on *Region names* in the Overlays menu, double clicking the region and giving it to the country. A region with a gatherer or a shipyard in it can't be handed to another country or made unowned, as with a city. (Militia units are not part of this: they belong to a country of their own, which can change.)
- **Owned regions are drawn** in their owner's color (a tint over the ground and a line in that color round them). The tint is see-through up close, so the ground shows, and gets more solid the farther away it is, from about 150 m to 3.5 km, so areas are easy to make out zoomed out. This is the **Country areas** overlay, on at the start and turned off in the [overlays menu](#overlays-menu). It works with or without the thin region lines of **Show regions**.

There is not yet a way to give regions to a country by hand; `DaySave::set_region_owner` does it, with those rules, for when there is.

## Overlays menu

The **Overlays** button in the footer, just left of the gear, opens a panel of layers drawn over the map, each with a switch. Click the button again, or press Esc, to close it. Only one of this and the options panel is open at a time.

- **Country areas**: the regions that countries own, in their colors (see [Region ownership](#region-ownership)). **On** when the game starts; greyed out, with a note, for a map that has no regions. Like the options, it isn't saved.
- **Region names**: the names the regions have been given, written on the map, and a way to change them (see [Region names](#region-names)). **Off** when the game starts.
- **Named places**: the names the rivers and lakes have been given, written on the water, and the places you have labeled, with a way to change them (see [River and lake names](#river-and-lake-names) and [Places](#places)). **Off** when the game starts.

## Options

The gear button at the right end of the footer opens the options panel above it. Click it again, or press Esc, to close it. While the mouse is over the panel, it doesn't move the camera.

- **Show regions**: draws thin lines between the map's regions, and leaves the ground as it is. It is **on** when the game starts. It is greyed out, with a note, for a map that has no regions. Turning it off lasts until the game closes; it isn't saved, so it is on again next time.

## Cities

A city has a name, belongs to a country, stands on the map, and has a population from 100 up to 100,000. Once the game has a country and a person but no city, it asks you to place the first one: move the mouse over the map, where a ring and a preview of the starting buildings show where it would go (green if it can, red if not, with the reason in the prompt), and click on dry land that is not up in the mountains. A drag still moves the map, so only a click places it. A popup then asks for the city's name (Esc gives up and goes back to placing it). The city starts with 100 people, belongs to the player's country, is reported in the newsreel, and the camera flies to it. Two cities can't have the same name.

**Hover over a city** to see its name in a label on top of it, and its country and its population (with commas, like 12,345) each in a small label of its own, round it. Everything else on the map that can be hovered over is shown the same way (`radial_tip.rs`): cities, buildings, militia, armies, ships, people, regions, rivers, lakes and resource deposits. A city counts as under the mouse when the mouse is over its buildings or just beside them, with a little extra room so a far-off city is not hard to point at.

**Click a city** to open its popup, which shows its name, its country (with the country's color) and its population. A click is a press and release that hardly moves, so dragging the map over a city doesn't open it. Esc, Enter, the Close button, or a click outside the popup closes it.

**Under siege:** every city has an *Under siege* switch in its popup, off when the city is founded. It is saved with the city (`under_siege`), carries forward from day to day, and each city has its own. Nothing in the game reacts to it yet: it is for the rules that will.

**Changing a city's country:** click the country row of the popup to open a list of the countries (the current one is marked), and click another to give the city to it. The city's region goes with it, so it is owned by the new country (see [Region ownership](#region-ownership)). If another city of the old country stands in the same region, the change is refused with a message saying which, since a region can only belong to one country. The change is saved as soon as it is made. Esc closes the list first, and then the popup.

**Settling a new city:** a country can found more cities once it has one. Click a city of the country being played and press *Settle a new city* in its popup (it shows the cost, or why it can't be done). The popup closes and the prompt asks you to click on dry land, as for the first city, with the same ring and preview, then asks for the name. A new city **takes 100 people from the city you settled it from**, which must be one of the country's own and be left with at least 100 (so it needs 200), and costs **10,000 coins, 1,000 wood, 1,000 stone and 100 iron**. It starts with those 100 people. The place is refused (red, with the reason) if the ground is unfit, the region belongs to another country, or it is too close to another city (the buildings plus 20 m of clear ground between). Esc gives up, first the name and then the placing. The region becomes the country's, as for the first city. Nothing is taken unless the city is founded. The newsreel says **"Aldoria settles Highmark in Region 3, a city of 100 people from Port Aldor for 10,000 coins, 1,000 wood, 1,000 stone and 100 iron"**. The rules are in `day/cities.rs` (`settle_problem`, `settle_city`) and the costs in `city.rs`.

A city is drawn in 3D, like the trees, and its size follows its population. A city too far away to be seen in the haze isn't drawn, and when a new day changes every city's population, their shapes are built again a few at a time over the next frames (as many as fit in 4 ms a frame), each shown as it was until its turn, so that the new day doesn't stall the game. Its size goes by how many times the population has doubled, so each tenfold, 100 to 1,000 to 10,000, is the same step up. **A city stops growing in size at 50,000 people.** The population can go on up to 100,000, but the city looks the same from 50,000 up. A city grows outward from where it was placed, so the buildings it already has stay where they are. Buildings stay off the water and the mountains.

**A city never grows outside the region it was founded in.** Every building, wall to wall, has to stand in the same region as the city's middle. The regions come from the map, so how big a city can look depends on how big the map's regions are: a city of 50,000 or more is up to about 450 small buildings packed over roughly 130 m, and in a region only 150 m across it fills the region and no more. If a map has no regions, the ground is the only limit. Make the regions bigger in the editor's Regions tool for room to grow.

**The look goes from medieval to a European city of the 1800s as it grows.** A village of 100 is a few timber-framed houses with steep thatched or tiled roofs. A town has a church with a tower and spire among the houses, which keep clear of its walls, and townhouses. A city of tens of thousands has tall brick and stone blocks of four to six storeys with hipped slate roofs and chimneys in the middle, townhouses around them, and timber houses at the edge, with up to three churches. The buildings are small and close together: houses are 3 to 4 m wide and blocks 5 to 6 m, on a grid 5.5 m apart, so a city is packed close however small: even a village of 100 is a tight cluster of houses, not a scatter. Nothing is taller than a church spire. The newest, grandest buildings are in the middle.

**Close up, the buildings have detail.** The shapes (`city_mesh.rs`) have roofs that overhang their walls, stone footings, cornices under the eaves of masonry, chimneys with caps, dormer windows in the roofs of some townhouses, and a gilded finial and cross on each spire. The rest is drawn by the city shader (`city_view.rs`) from a style carried in each face: courses of brick or blocks of dressed stone, timber frames with braces and shutters, framed windows of glass that shows the sky, pointed windows of coloured glass in churches, and courses of tiles or slate on the roofs, with every roof and wall aged a little differently. Lighting has the sun, the sky from above and the warm ground bounce from below. Fine detail fades with distance, so far away a city is just its colors. Roofs are slate, tile, thatch or green copper, and no two buildings are quite the same shade.

This is all in the game (`city*.rs`); the map and the generic map view know nothing about cities. A city is saved in the day's file, and carries forward:

```json
"cities": [ { "id": "47067f7a-fdac-4040-b652-873cebb0c53d", "country": "3f2b8c1e-5a47-4d0e-9b6a-7c1d2e8f4a90", "name": "Port Aldor",
              "x": -120.0, "z": 441.4, "population": 100 } ]
```

## Shipyards

A shipyard is where a country builds warships (see [Warships](#warships)). There are two sizes, **small and large**, but **only a small shipyard can be built**: it has one row in the *Buildings* menu below the gatherers, and a small one can then be **upgraded to a large one**. Building a small shipyard (in a region the country owns) costs **10,000 coins, 1,000 stone, 1,000 wood and 500 iron**, and upgrading it costs the same again (both are constants in `shipyard.rs`, so each can be changed on its own). The country being played pays for each, and owns the shipyard.

- **It has to be on a coast.** Click dry ground with the sea (shallow or deep water, not a river or lake) within 30 m of it. The marker follows the mouse, green where one could go and red where it can't, with the reason in the prompt: off the map, not dry land, not on the coast, in a region another country owns, or too close (25 m) to another shipyard.
- **Click a shipyard to open its popup,** which shows its size, country and region. Its country is whoever owns its region, so it can't be changed here. The popup has an *Upgrade to a large shipyard* button with what it costs, or why it can't be done (not enough of something, or it belongs to a country other than the one being played), and a *Build a small warship* and a *Build a large warship* button (see [Warships](#warships)). A large shipyard is as big as it gets. The upgrade keeps it where it is. Esc closes the popup.
- **It is drawn as a yard on a square plot** with a band of its country's color: a slip of blue water along one side, and a ship on the stocks, ribbed from end to end and planked from the stern, with scaffolding and a crane; the large one has the bigger plot, a longer ship further on, a second crane and a storehouse (see [Pieces on the map](#pieces-on-the-map)). Hovering shows a panel with its country and region.
- **The destroy tool removes one** for nothing, and nothing is paid back. A country that owns a shipyard can't be deleted.
- It goes in the newsreel: **"Aldoria builds a small shipyard in region 5 for 10,000 coins, 1,000 stone, 1,000 wood and 500 iron"**, **"Aldoria upgrades its small shipyard in region 5 to a large shipyard for 10,000 coins, 1,000 stone, 1,000 wood and 500 iron"** **"Aldoria's large shipyard in region 5 is destroyed"**. A shipyard is saved in the day's file (`shipyards`: its `id`, `kind` (`small` or `large`), `country`, `x`, `z`, `region`, and `ready_on`, the first day it can build a ship again, if it is resting) and carries forward. The rules are in `shipyard.rs`, the tool in `shipyard_tool.rs`, the popup in `shipyard_popup.rs` and the drawing in `shipyard_view.rs`.

## Warships

The second unit. A **warship** is built at a shipyard and behaves like a militia (it belongs to a country, which can change, and pays to keep it; it has 200 movement points a day; it is selected, moved, renamed and got rid of in the same way) except that it **sails instead of walking, and only on the water its size can use**. There are two sizes (`ShipKind` in `ship.rs`):

| | Small warship | Large warship |
|---|---|---|
| **Sails** | rivers, lakes and shallow water | shallow and deep water |
| **Costs to build** | 2,000 coins, 400 wood, 100 iron, 50 sulphur | 10,000 coins, 1,500 wood, 600 iron, 200 copper, 200 sulphur |
| **Upkeep** | 50 coins a day | 250 coins a day |
| **Cost of a meter of water** | 0.5 movement points (about 400 m a day) | 0.4 points (about 500 m a day) |
| **Built at** | a small or a large shipyard | a large shipyard only |
| **The shipyard then rests** | 5 days at a small shipyard, 3 at a large one | 10 days |

A small ship can go where a large one can't (up a river, into a lake) and a large one can cross the open sea. Neither can go on land, nor on the other's water: a small ship stays out of the deep sea, and a large one out of the rivers and lakes. Paths, roads and bridges are nothing to a ship. All the figures are constants in `ship.rs` and `shipyard.rs` (`ShipyardKind::break_days`).

- **Build one from the shipyard's popup.** Click a shipyard, and under *Upgrade* there is a button for each size, with what it costs and how long the shipyard rests after, or why it can't be done: the shipyard belongs to a country other than the one being played, a small shipyard can't build a large ship ("upgrade it to a large shipyard"), the shipyard is resting ("it can build another in 3 days"), or the country can't pay (coins first, then each material, saying which is short). The *Ships* row of the popup, and the shipyard's tooltip, say whether it is **ready to build** or **resting for N days**. The country being played pays, and the shipyard has to be its own.
- **It starts on the water beside the shipyard,** in the nearest water its size can sail (rings of 12 to 96 m round it, each ship of a shipyard on a different side, 22 m apart). If there is no such water, nothing is built and the popup says so: a shipyard on the coast with only deep sea by it can't launch a small ship.
- **It is drawn as a ship** in a ring of gold and of its country's color that floats on the water round it (so it is known for a unit that moves): a small one has a wooden hull with a band of its country's color, one mast and a sail striped in its country's color; a large one is longer, with a dark hull, a row of gun ports in a band of its country's color, a castle at the stern and three masts of white sails. It faces the way it last sailed and rocks on the water, more while it sails. Hovering shows labels (country, the water it sails, built, upkeep), a click selects it and tints the water it can reach, a click on a tinted spot sails it there, and a second click on it opens its popup.
- **The popup** has the ship's name (click to rename it there), country (click to give it to another country, which pays to keep it from then on), size, the water it sails, when it was built, upkeep and movement points, and a *Scrap* button, clicked twice to be sure; it is gone, and nothing is paid back. A ship that is still sailing can't be scrapped until it arrives. A country that has a ship can't be deleted.
- **A ship is one vessel,** so it has no members and can't be combined with another or split, as a militia can.
- **Upkeep.** The last rule of the day has each country pay for its ships, the oldest first, after it has paid for its militia. **A ship it can't pay for is abandoned by its crew and is gone**: a country with no money loses all of its ships, and one with money for some keeps those (a country that can't pay the 250 of its oldest, large ship but can pay the 50 of a newer, small one keeps the small one).

In the newsreel: **"Aldoria builds Small warship 3f9a2b1c in region 5 for 2,000 coins, 400 wood, 100 iron and 50 sulphur"**, **"Aldoria pays 300 coins to keep its ships"**, **"Sea Wolf sails to region 5, spending 35 movement points"**, **"Small warship 3f9a2b1c is renamed Sea Wolf"**, **"Sea Wolf passes from Aldoria to Brevon"**, **"Sea Wolf is scrapped"** and **"The crew of Sea Wolf desert for want of pay, and it is abandoned"**. A ship is saved in the day's file (`ships`: its `id`, `name`, `kind`, `country`, the `built` date, its position `x` and `z`, and its `points`) and carries forward. The rules are in `ship.rs` and `day/ships.rs`, the water movement is `reach_by_water` in `movement.rs`, and the drawing and popup are in `ship_view.rs` and `ship_popup.rs`.

## Barracks

A **barracks** is where a country trains soldiers, as a shipyard is where it builds ships. It has one row in the *Buildings* menu (after the shipyard) and is placed with the same kind of tool: click dry ground (not in the mountains; it need **not** be on a coast) in a region the country being played already owns. The marker is green where one could go and red where it can't, with the reason in the prompt: off the map, not dry land, too high in the mountains, in a region another country owns or nobody does ("claim it first"), or too close (25 m) to another barracks. It is drawn as a small fort on a square plot with a band of its country's color: walls with battlements, a gatehouse, a round tower at each corner with a pointed roof of its country's color, a hall, straw men to train on and a great banner. The destroy tool removes it for nothing. Like a gatherer or a shipyard, **it belongs to whoever owns its region, goes with the region, and keeps the region from being given away**; a country that owns one can't be deleted.

**What it costs** (constants in `barracks.rs`): **5,000 coins, 500 stone, 500 wood and 200 iron**, about half a shipyard in coins, stone and wood and under half in iron, since it is a land building and a plainer one.

**Training soldiers.** **Walk a militia of the country being played up to a barracks** and when it gets there, within 60 m and in the same map region, the question comes up on its own (a unit that couldn't be trained there, for money, rest or region, is not asked; one that is asked once and says no is asked again only when it next walks up). Or, with the militia picked and already next to it, **click the barracks**, which says why if it can't be done. The question asks: a question comes up asking whether to train it there, with what it costs and what the country has. **The militia does not move**, whether you say yes or not, but **training it uses up the rest of its movement for the day** (it has them again tomorrow); if it is too far off, the click says to move it closer, and a militia that is still marching has to get there first. "Train" is dimmed, with the reason, if the country can't pay, the barracks is resting or broken, or the militia is another country's or trained already. (Clicking a barracks with nothing picked opens its popup, which says how it works and mends it.) The whole militia is converted: **every member costs 20 coins and 1 iron** (twice what raising a member cost in coins, and iron for a weapon and armor), so 150 members cost 3,000 coins and 150 iron, and a full militia of 1,000 costs 20,000 coins and 1,000 iron. Nobody is lost: the members are the same people, now soldiers. **To train only some of a militia, split it first** (a group split off soldiers is soldiers too). The coin is asked for first and then the iron, and a refusal says which is short. A militia in another region, of another country, or soldiers already is not trained, and says why.

**There is a cooldown.** A barracks trains one group at a time and then **rests for one day for every hundred members it trained**, rounded up: 1 day for up to 100, 3 days for 250, 10 days for 1,000 (`rest_days` in `barracks.rs`). Without one, a country with the money could turn all its militia into soldiers in a single day; with it, the biggest group ties a barracks up for 10 days, and a country that wants soldiers faster builds more barracks. The popup and the hover panel say whether it is **ready to train** or **resting for N days**, and a resting barracks says "can train again in 2 days" and trains nothing.

**Soldiers.** A trained group is the same unit (it can move, be split, be besieged, and keeps its name and members), shown as figures **in steel, with helmets, pikes and shields of their country's color**, under a square banner, **on a steel rim** instead of a gold one, and its popup and panel say *Soldiers* and *Soldiers raised in...*. **Each soldier costs 3 coins a day to keep** instead of 1 (`SOLDIER_UPKEEP` in `militia.rs`), paid and deserting in the same way, so a trained 100 costs 300 a day. **Soldiers can only be combined with soldiers**, and militia with militia: the combine list leaves out the other kind, and the day refuses it. A militia saved before barracks existed is not trained.

It goes in the newsreel: **"Aldoria builds a barracks in region 5 for 5,000 coins, 500 stone, 500 wood and 200 iron"**, **"Aldoria trains Harbour Guard, 150 members, as soldiers in region 5 for 3,000 coins and 150 iron"** and **"Aldoria's barracks in region 5 is destroyed"**. It is saved in the day's file (`barracks`: its `id`, `country`, `x`, `z`, `region` and `ready_on`, the first day it can train again, if it is resting; and `trained` on a militia) and carries forward. The rules are in `barracks.rs`, the tool in `barracks_tool.rs`, the popup in `barracks_popup.rs`, the training question in `train_prompt.rs` and the drawing in `barracks_view.rs`.

## Militia

The first unit. A **militia** is a group of a city's people under arms, and it belongs to a country. It is made in the city popup, under **Raise militia**: a slider chooses how many members, and the button says what it will cost.

- **One group a day from each city.** A city that has raised a militia today can't raise another until the next day; the popup says so. Each city has its own turn.
- **No more than a tenth of the city, and no more than 1,000.** A city of 2,000 can raise at most 200; one of 10,000 or more can raise 1,000, which is the most a militia can have and so the most a city can raise in a day. The members **come out of the city's population**. (A city's population is brought back up to 100 by the population rule on the next day, so a village of 100 that raises 10 has 100 again the day after.)
- **10 coins a member to raise.** The country the city belongs to pays, and the slider stops at what it can afford. There is no militia at all if it can't pay for one member.
- **1 coin a member a day to keep** (trained members cost more: 2 for archers, 3 for soldiers from a [barracks](#barracks) and 5 for cavalry, about a tenth a day of the coins it took to raise and train them). The last day rule, after income, has each country pay for its militia, the oldest first. **A member it can't pay for deserts**, and doesn't go back to a city: a country with no money (or in debt) loses all of its militia, and one that can pay for some keeps that many. A militia with no members left is gone.
- **It has a name, which can be changed.** It starts out as its city and the first part of its id, like **"Port Aldor 3f9a2b1c"** (a group split off a militia is named the same way, for the same city and its own id). Click its name, on the selected bar or in its popup, to give it another (see [Renaming](#renaming); up to 64 characters, tidied like any name); two can share a name.
- **It can be disbanded.** Click *Disband* at the bottom of its popup, and again to be sure (Esc or any other click takes it back). It is gone, and its members just disappear: like deserters, they don't go back to a city, and the coin it cost is not given back. A militia that is still marching can't be disbanded until it arrives. It goes in the newsreel: **"Harbour Guard is disbanded, and its 100 members disappear"**.
- **It can be under siege (surrounded), as a city can.** Click a militia and use the **Under siege** switch in its popup (the player sets it; nothing sets it automatically). A day rule, just before the militia are paid for, has each besieged militia **lose 5 to 10 percent of its members** (a random percent for each, the same range as a besieged city), **rounded up so that even a small one loses at least one**, and never fewer than 1 member are left (as a city never has fewer than 100). A free militia doesn't change. Because the rule comes before the upkeep, the country pays only for the members that are left. Combining a besieged militia with another makes the whole besieged, and a detachment split off one is besieged too. It goes in the newsreel: **"Harbour Guard, a militia of 200, is put under siege"**, **"The siege of Harbour Guard, a militia of 200, is lifted"** and **"Harbour Guard, under siege, loses 15 members and falls to 185"**; the hover panel says *Under siege*. It is saved as `under_siege` on the militia.
- **It belongs to a country, and that can change.** It starts with the country of the city it was raised in. Click it and click the country row of its popup to give it to another country, which pays to keep it from then on. A country that has a militia can't be deleted, as with its cities and gatherers.
- **It is raised outside the city,** drawn up on dry ground a little beyond the edge of its city (each militia of a city on a different side, well apart), and can be moved from there (see [Militia movement](#militia-movement)). It is drawn as **a band of figures** in brown, with straw hats and spears, on a **round base** with a gold rim round a disc of its country's color, with a pennant of its country flying behind them: **a figure for every two hundred members** (up to five), so that a bigger militia is the bigger band (see [Pieces on the map](#pieces-on-the-map)). It faces the way it last went, and while it walks it steps along. Hovering over it shows a panel, and clicking it selects it, and a second click opens its popup (name, country, members, when it was raised, its upkeep and movement points).

Everything about it goes in the newsreel: **"Aldoria raises Port Aldor 3f9a2b1c of 150 in Port Aldor for 1,500 coins"**, **"Aldoria pays 150 coins to keep its militia"**, **"40 members of Harbour Guard desert for want of pay, leaving 60"** (or **"All 100 members of Harbour Guard desert for want of pay, and it is gone"**), **"Harbour Guard passes from Aldoria to Brevon"** and **"Port Aldor 3f9a2b1c is renamed Harbour Guard"**. A militia is saved in the day's file with the rest of the world (`militias`: its `id`, `name`, `country`, the `city` it was raised in, the `raised` date, its `members` and where its camp is, `x` and `z`) and carries forward. The rules are in `militia.rs` and `day/militias.rs`, and the drawing in `militia_view.rs` and `militia_popup.rs`.

## Militia movement

A militia has **200 movement points a day** (`DAILY_POINTS` in `movement.rs`), which it gets all of back by a day rule just before the militia are paid for. A new militia starts with all of them. A meter of ground costs points by what it is:

| Ground | Points a meter | Meters for 200 points |
|---|---|---|
| Open land | 1 | 200 |
| Path | 0.6 | about 333 |
| Road, and bridge | 0.3 | about 667 |

- **A bridge acts the same as a road.** A militia **can't cross water**, rivers or lakes or the sea, except on a bridge, and **can't enter a mountain** (ground as high as a city can't be built on) except along a path or a road. A path or road that has failed is ruined, so it counts as open land; a bridge that has failed is not there.
- **It can step on to a path or a road anywhere along it**, not only at the ends of a segment, and the cost is worked out cell by cell on the map's own 4 m grid, going in any of the eight directions, never cutting the corner of water.
- **Click a militia to see where it can go.** It is *selected*: every spot it can still get to is tinted over the map, **green where it would have most of its points left, through yellow, to orange where it would have the fewest**. A **bold white line** runs all round the edge of the area (the edge is where its points run out, or where water or a mountain stops it), and **fainter white lines mark each 50 points of the way**, so that how far a spot is can be read off; there is no panel for it, and its points are in its popup. **Click a tinted spot to move it there**: the cost (rounded up to whole points) comes off its points and the move is saved at once, and the militia **walks there**, along the cheapest way that was found, which follows paths and roads and goes round water. While it walks the tint is put away and it can't be sent anywhere else; when it gets there the tint is made again for what is left. A click anywhere else, or Esc, puts it away, and a note above the footer says why when it can't go where it was sent. **A second click on the militia opens its popup** (name, country and the rest, now with its movement points). With no points left the tint is only the spot it stands on.
- **The newsreel says where it went:** **"Harbour Guard marches to region 12, spending 38 movement points"**. A militia's points are saved with it (`points`), so a game opened again in the middle of a day has them as they were.

The reach is found by `movement::reach` (Dijkstra's way over the map's cells, with the paths, roads and bridges laid down along the lines they are drawn on, so it follows the way round a lake that a path takes), made into the tint by `movement_mesh.rs` and drawn by `movement_view.rs`. The walk (`walk.rs`) is only for showing: the day has the militia at its new place from the moment it is sent, so a game saved or closed in the middle of a walk has it there. It goes at about 70 meters a second, though never less than a little over half a second nor more than 5 seconds however far, eases in and out, and the band steps along as it goes (the way is smoothed, so it doesn't follow the cells' steps); clicking or hovering over it finds it where it is shown. Militia getting in each other's way comes later.

## Battle map

When **militia or ships of two or more countries stand in the same region** (those in forts count), a panel at the top left, under the units list, lists the region: **"Face to face: open battle map"**, with the region and the countries. Click a row to open that region's battle map. People and buildings are shown on it, but people alone, or a city or fort with no army of its country there, make no battle.

The battle map shows **only that region**, with its ground, water, trees, rocks and ore (all lying flat on the ground, so that they hide no unit), cities (each only a small town piece, so as to leave the ground to the units), buildings, forts, paths, roads, bridges and units, against a dark background. Each unit of an [army](#armies) stands for itself there, formed up close together and facing the enemy: **soldiers and militia in the center, cavalry on both sides and archers behind**, with any people travelling with the army at the rear. A unit in no army stands on its own, and opposing units that are very close fall back to leave a gap between them. Units and buildings are drawn much smaller than on the main map, and keep one size on the ground (zoom in to see them closer), so that the region has room to move about in. A list at the right says what each country has there, and the unit or city under the mouse says who it is. The camera works as on the main map (W A S D, Q / E, wheel, right-drag, N), kept to the region. **Back to the map**, or Esc, closes it.

A battle has **turns of its own**, apart from the days of the game. The country that **owns the region** is defending it and moves first; on ground that none of those fighting owns, who goes first is drawn by lot, and with three or more countries the others follow in an order drawn by lot too. In its turn a country clicks one of its units (militia, ship or person) to tint where it can go, and clicks a tinted spot to move it there. A unit goes **a quarter as far in a turn as in a day** (cavalry still twice as far as the rest), can move more than once until that is used up, stays in the region, and can't pass close by another country's militia or ships. **End turn**, or Enter, passes to the next country; the bar at the top says the round and whose turn it is, and the ring on each unit's bubble shows what it has left. Esc puts down the picked unit. A battle that is left is taken up again where it was while the game stays open, unless the units in the region have changed on the main map. A battle uses up **no movement points** on the main map.

**Fighting.** With a militia picked, the enemies it can attack from where it stands are ringed in red, and the bar at the bottom says, over one, what attacking it would likely cost each side. Click a ringed enemy to attack. A militia fights one standing **next to it**, and both sides lose members; **archers** that haven't moved this turn can instead **shoot** at one up to about five unit-widths off, which nothing answers. Attacking ends that unit's turn. What a blow takes goes by how many members the attacker has, how hard its kind hits and how well the other's stands, with a little luck: soldiers hit hard and stand best, cavalry hit hardest but much less hard against soldiers' pikes, and archers are weak hand to hand. A militia left with no members is destroyed. Units in forts or aboard ships can't be reached yet, and only militia fight. The latest happenings are listed at the bottom left.

**How it ends.** The battle is over when one country is left on the field, the others destroyed or withdrawn (**Withdraw**, at the top, takes the country whose turn it is off the field as it is), or after **10 rounds**, when the owner of the ground holds it (on ground none of them owns, nobody wins). A card then says who won and what each side lost, and **Apply to the game** puts the losses into the day and the newsreel, with the destroyed units gone. A battle doesn't change who owns the region by itself: if the winner doesn't own it, the card also offers **Take the region** (a region with another country's city in it can't be taken this way).

While a battle is under way its militia and ships **can't be moved on the main map**, nothing can march into its region, the region's row in the battle panel says so, and the day **can't end** until the battle is over and applied. Changing the units in the region some other way (training, splitting, disbanding and so on) calls the battle off.

It stands **outside the days of the game**: it is a look at the day as it was when it was opened, nothing on it changes the game, and the day can't be ended from it. It is where turn-based battles are to be fought; there are none yet. The code is in `battle.rs`, and `MapView::set_only_region` does the drawing of one region.

## Armies

Militia, soldiers, archers and cavalry of one country can be put together **for a while, to move as one**. **A unit starts an army** from its own popup: click the **Army** row and choose **Start an army with this unit** (it has to be on the map, not in a fort or aboard a ship, and in no army). The army's own popup comes up, and the army is **one unit for now**. **All the rest move in:** **walk a unit of the country you play up to an army**: when it gets within 60 m of one in the same region, a question comes up asking whether it should join (and the other way about, an army that walks up to a unit that is in no army asks whether that unit should join). You can also pick a unit that is already next to an army and click the army (or pick the army and click the unit): units stand close enough to be drawn over each other, so the click counts anything it goes through, not only what is in front. The question comes up even if you switched to another country while the unit was still walking. Nothing is asked if they can't join, and a no is not asked again until a unit walks up again (`arrival.rs`). Saying yes moves the unit you picked to where the army stands (and if it is in an army itself, all of that army comes with it); saying no moves nothing. "Join" is dimmed, with the reason, if they can't (another region, in a fort or aboard a ship). There is no adding by name from a list. A unit that is too far off is picked instead; to pick one that stands next to the army already picked, press Esc first (`join_prompt.rs`). A unit that is not in an army can't be moved onto another that isn't either: one of them has to start an army first. **People can travel with an army too.** Walk a person of the country you play up to an army (within 60 m, same region) and, when they get there, a question comes up asking whether they should travel with it (and an army that walks up to a person who travels with none asks the same; or pick the person and click the army). Yes puts them where the army stands. From then on they **go where the army goes, at no cost to them or to it**, are not shown for themselves (the army's popup has a **People** tab, with a **Leave** button for each, and the person's own popup says who they travel with), and can't be moved alone. They leave from that tab, or when the army is broken up, they go into a fort or aboard a ship, or change country. A nomad can't join, and an army with no unit of their country left carries nobody. This is `arrival.rs` and `Person::army`.

**The army popup** opens on a second click on an army (a second click on it while it is selected). Its name is at the top, and clicking it turns it into a textbox to **rename** it in (Enter or a click elsewhere keeps it, Esc gives it up; until then it is "Army" and part of an id). Under it are two tabs:

- **Overview:** its country, members, movement and upkeep.
- **Units:** each unit in it, with the icon of its kind (a spear for militia, a shield for soldiers, a bow and arrow for archers, a horseshoe for cavalry). **Remove** takes it out, to stand a little way off (an army of one has no Remove: break it up); click the rest of its line to open the unit's own popup.

At the bottom: **Break up the army**, and **Close**.

How an army behaves:

- **Moving** any of them moves them all, as far as the one with the **fewest movement points** left, so an army marches at the speed of its slowest. Cavalry keeps what it didn't use, and can ride on after leaving.
- **On the map** an army is one piece of its own, standing where its biggest unit does: a commander's tent, a war banner and a guard on a bigger base with a crimson rim. It has no label of its own on the map; its hover labels give its country and how many members it has of each kind (militia, soldiers, archers, cavalry).
- Each stays the unit it was, with its own members, kind, upkeep, siege and pay. Nothing is combined (that is still *Combine with*, for units of one kind).
- A unit that goes into a fort or aboard a ship, is given to another country, or is split off, is not in the army. A unit left alone in an army is still an army, of one. An army lasts from day to day until it is broken up.
- **On the battle map** each unit stands for itself.

The rules are in `army.rs`.

## Pieces on the map

The gatherers, shipyards, barracks, militia and ships are drawn as **painted miniatures**: each is a small model on a base, lit by the same sun and sky as the terrain and faded by the same haze, so that it has light and shade, and made to be told apart at a glance from the side and from above. What each looks like is in `miniatures.rs`, built with `model.rs` (the shapes: boxes, columns, cones, rods, balls, domes, roofs and bent sheets for flags and sails, and the shader that lights them). `pieces.rs` stands them on the map and sizes them, and `gatherer_view.rs`, `shipyard_view.rs`, `barracks_view.rs`, `militia_view.rs` and `ship_view.rs` draw each kind.

- **A building is fixed, and stands on a square plot**: a dark slate slab with sloping sides, a band of the color of the country it belongs to, and the ground it stands on. **A unit can move, and stands on a round base**: a metal rim round a disc of its country's color (or, for a ship, a ring of them on the water). So the shape of the base tells the two apart from any distance, and its color tells whose it is.
- **Each kind has a shape of its own**, which shows from the side, **and a color of its own**, which shows from above:

| | From the side | From above |
|---|---|---|
| Woodcutter | three pines, a thatched hut, a log pile and an axe in a stump | green, on grass |
| Sawmill | a mill with a water wheel on its race, a saw bench, stacks of planks | a red roof by blue water |
| Stonecutter | rough boulders, a hoist of three poles lifting a block, cut blocks | gray and white, on dirt |
| Quarry | a face cut in white steps into a grassy hill, a derrick, stacked blocks and a cart | white steps |
| Iron mine | a hill of dark rock with a timbered way in, rails and an ore cart, a headframe with its wheel | dark rock and rust red heaps |
| Copper mine | a smelter with a tall brick chimney, green ore, stacks of copper ingots, a shed with a green copper roof | green heaps and orange ingots |
| Sulphur pit | a crater ringed with yellow mounds, a vent, heaps and baskets of sulphur | a yellow ring |
| Oil well | a tall timber derrick, a red pump, a black tank, a pool of oil and barrels | dark, with a black pool and a round tank |
| Shipyard | a ship on the stocks with ribs and scaffolding, a crane, a slip of water | sand and blue water |
| Barracks | a walled fort with battlements, a gatehouse, corner towers with roofs of the country's color, a banner | a square of walls with a colored dot at each corner |
| Militia | figures in brown with straw hats and spears, a pennant, on a gold rim | straw hats on the country's color, in gold |
| Soldiers | figures in steel with helmets, pikes and shields of the country's color, a square banner, on a steel rim | steel helmets on the country's color, in steel |
| Warship | a hull with a striped sail (small), or three masts, gun ports and a stern castle (large) | a hull in a gold ring |

- **The greater ones are bigger.** The woodcutter and the stonecutter have the smaller plot, and a large shipyard the biggest. A militia has a figure for every two hundred members, up to five.
- **Things move.** Flags wave. A gatherer that is working turns its water wheel, nods its pump, winds its headframe, smokes from its chimney, or steams and burns blue in its vent; one that isn't is still. Ships rock on the water and face the way they last sailed; militia face the way they last walked (one that hasn't moved since the game was opened faces a way of its own).
- **They are sized by how far the camera is from them**, about 2% of the distance in radius (`SCREEN_SHARE` in `pieces.rs`), so that a piece takes up about the same room on the screen from a medium distance or from close by, but **it stops growing at 48 m in radius (about 100 m across)**, so that from way out the pieces get smaller on the screen and don't crowd the map. It is never smaller than 16 m across. Close up they are small beside the cities. A plot stands on the highest ground under it, so none of it is buried. Hovering over one still shows its panel and clicking it still opens its popup or, for a unit, selects it; what the mouse points at is the box that holds the whole piece. The placing tools show the piece in green or red where it would go, and the destroy tool shows what it would pull down in red, with a frame round it.
- **From far out they are smaller and simpler.** Up to 500 m from the camera a piece keeps its 2% share of the screen; beyond that its share falls with the distance (to the power of -0.6, `NEAR` and `SHRINK` in `pieces.rs`), so from 2 km a piece is about half the size on the screen and from 5 km about a quarter, instead of crowding the map (it still grows a little in meters so it can be found). **From 900 m (`SIMPLE_FROM`) a piece is drawn in a simpler form** (`build_simple` in `miniatures.rs`): the same base, colors and outline but from a handful of still shapes: a militia is a few columns with round heads and a flag, a ship a hull, ring and flat sails, a building its plot and one or two signature shapes (pines, red roof, stepped quarry, headframe, derrick and tank, castle with four towers). Detail comes back as the camera comes in. **The red warning icons of the alerts and the unit bubbles shrink the same way**, down to 40% and 55% of their full size, and lose their exclamation mark or siege tower when too small to show it.
- **Units have a bubble over them when the map is seen at an angle.** Tilt the camera (right-drag) and a small round bubble with a tail hangs over each militia and ship, **filled with its country's color**, so that whose it is can be told from the side, where its base can't be seen. Round it is a **green ring for the movement points it has left today**, going round from the top like a clock: full when it hasn't moved, part of the way round when it has, and gone when it can move no more. A **militia under siege** has a **red badge with a white tower** at the bubble's top right. The bubbles are the same size on the screen however far off the unit is, nearer ones are drawn over farther ones, and they sit over the map but under the interface. They fade out as the camera tilts towards straight down and are gone from straight above (as the camera starts, and after pressing N), where the base already shows the country (`unit_bubbles.rs`).

## Calendar and saved game

A year has 10 months and a month has 20 days; a day is written `year-month-day`, and the first is 1-1-1.

The saved game is in the `Saves` folder of the data folder (`C:\Users\nrspring\OneDrive\Secure\Projects\NWorld`):

- `Saves\game.json` is the main file. It holds the current day, which tells the game which day to load at startup.
- `Saves\Days\year-0001_month-01_day-01.json` is the state of one day. Every day gets a file, and they are kept forever for statistics. Names sort in date order.

With no `game.json`, the game starts a new game: the day is set to 1-1-1 and `game.json` and the first day's file are written. A file that exists but can't be read stops the game with a message and is never overwritten. All files are plain JSON with a version number (a day's file is version 2, the one that refers to everything by GUID; earlier day files named things by name and can't be loaded), and are written through a temporary file so a crash can't leave half a file.

## Countries and the newsreel

A day's file also holds the countries, the people and that day's newsreel:

```json
"title_types": [ { "id": "5c76242a-e7a0-4751-aa52-0d295a219590", "name": "Head of State" } ],
"countries": [ { "id": "3f2b8c1e-5a47-4d0e-9b6a-7c1d2e8f4a90", "name": "Aldoria" } ],
"people": [ { "id": "9a1c0d52-7be3-4f68-a2c4-1d5e8b3f6a07", "name": "Mara Voss", "title": "President",
              "title_type": "5c76242a-e7a0-4751-aa52-0d295a219590",
              "country": "3f2b8c1e-5a47-4d0e-9b6a-7c1d2e8f4a90" } ],
"newsreel": [
  { "subject": "3f2b8c1e-5a47-4d0e-9b6a-7c1d2e8f4a90", "type": "country_founded" },
  { "subject": "9a1c0d52-7be3-4f68-a2c4-1d5e8b3f6a07", "type": "person_joined" },
  { "subject": "47067f7a-fdac-4040-b652-873cebb0c53d", "type": "city_founded", "population": 100 }
]
```

- **Countries and people** carry forward: the next day's file starts with the same ones. The country being played (the first one founded, until another is chosen in the countries menu) is carried forward too. Each person and each city belongs to a country by its id.
- **Ids:** every country, person and city has a GUID, and things refer to one another by it, never by name. A person's country is the country's GUID, and every news item stores the GUID of its **subject**, the primary thing it is about (the country founded, the person who joined, the city), in a `subject` field. The subject is only stored, for statistics: the newsreel never shows it, and its headlines look the names up when they are shown, so a name can change without breaking anything. Each kind of id is its own type in the code, so a country's id can't be used for a city. Ids are random GUIDs (version 4 UUIDs), made when the thing is founded.
- **The newsreel** belongs to its day alone: the next day starts with an empty one. Each item has a `type`, so statistics can count them by kind. Things like a country being founded are added to it, and it shows in the panel at the top right.

If the saved game has no country, a popup asks for the name of a new one when the game starts. Type the name and press Enter (or click **Found country**). The country is saved, and the day's newsreel reports it.

If there is a country but no people, a second popup asks for the name, the title and the **title type** of a person, and the person is added to the player's country. Tab (or the arrow keys, or a click) moves between the fields, and Enter moves on to the next one.

**Title types.** A person's title is what they are called ("President", "Sea Mother"); the title type is what kind of title it is, such as Monarch, Nobility or Clergy. There are none to begin with. The title type field is a drop-down: **type a kind to make it** (a "New" tag shows that it isn't known yet), and it is added when the person is. After that it is in the list, so later people can pick it: click the field, or press Down, to see the list, and type to narrow it. Pick one with the mouse, or with Down and Enter. Esc closes an open list.

Title types are saved in each day's file (`title_types`) and carry forward, in the order they were added. A person refers to theirs by id (`title_type`); a kind gets a random GUID when it is first typed.

## Autosave

The game saves itself. Every 30 seconds, if anything in the current day has changed since it was last saved, the day's file is written, and it is written once more when the game closes (Esc or the window's close button). A day that hasn't changed is not rewritten. Founding a country is saved at once. If a save fails, a red notice at the top of the window says why, and the game tries again at the next interval.
