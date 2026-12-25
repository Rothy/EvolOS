//! What the entries calculate, compared with results that were worked out
//! without them.

use evolos_made::{Event, Id, Made, Node, Shown, walk};
use evolos_views::{Choice, check};

use crate::Catalog;

/// Thursday, 24 December 2026, 15:04.
const NOW: f64 = 1_798_124_640.0;

fn open(id: &str, values: &str) -> Made {
    let ready = Catalog::built_in().get(id).expect(id);
    let choice = Choice::read(&format!(r#"{{"view":"{id}","values":{{{values}}}}}"#)).unwrap();
    let filled = ready.filled(&choice);
    assert!(filled.adjusted.is_empty(), "{id}: {filled:?}");
    Made::new(check(&filled.description).unwrap(), NOW, 1)
}

fn shown(made: &Made) -> String {
    let mut all = Vec::new();
    let tree = made.tree();
    walk(&tree, &mut |node| match &node.what {
        Shown::Heading(text) | Shown::Text(text) | Shown::Note(text) | Shown::Big(text) => {
            all.push(text.clone());
        }
        Shown::Alert { text, .. } => all.push(text.clone()),
        Shown::Facts(facts) => {
            all.extend(facts.iter().map(|(title, text)| format!("{title}: {text}")));
        }
        Shown::Table { rows, .. } => all.extend(rows.iter().map(|row| row.join(" | "))),
        _ => {}
    });
    all.join("\n")
}

#[test]
fn entries_calculate_what_people_expect() {
    let mut wrong = Vec::new();
    for (id, values, expected) in [
        (
            "age",
            r#""birth":"1988-07-09""#,
            &[
                "38 years old",
                "38 years and 5 months",
                "Days: 14047",
                "Day of birth: Saturday",
                "Friday, 2027-07-09",
                "197 days, then 39 years old",
            ][..],
        ),
        (
            "age",
            r#""birth":"2000-02-29""#,
            &["26 years old", "Days: 9795"],
        ),
        (
            "arrival",
            r#""distance":480,"speed":120,"pause":30,"hour":18,"minute":15"#,
            &["It takes 4 h 30 min", "19:34", "at 18:15, leave at 13:45"],
        ),
        (
            "bmi",
            r#""height":180,"weight":82"#,
            &["25.3", "Overweight", "59.9 to 80.7 kg"],
        ),
        (
            "budget",
            r#""income":3000,"expenses":[{"name":"Rent","amount":1100.5},{"name":"Food","amount":450}]"#,
            &["1449.50", "Expenses: 1550.50"],
        ),
        (
            "calorie-need",
            r#""sex":"Man","age":40,"height":180,"weight":82,"activity":"Medium""#,
            &["2713 kcal", "At rest: 1750 kcal", "2306 kcal"],
        ),
        (
            "countdown",
            r#""event":"Wedding","date":"2027-06-12""#,
            &[
                "170 days",
                "until Saturday, 2027-06-12",
                "24 weeks and 2 days",
            ],
        ),
        ("countdown", "", &["8 days", "until Friday, 2027-01-01"]),
        (
            "cups-to-grams",
            r#""amount":2.5,"measure":"cups","food":"Milk""#,
            &["610 g"],
        ),
        (
            "cups-to-grams",
            r#""amount":3,"measure":"tablespoons","food":"Oil""#,
            &["41 g"],
        ),
        (
            "cups-to-grams",
            r#""amount":500,"measure":"grams","food":"Sugar""#,
            &["2.53 cups"],
        ),
        (
            "currency",
            r#""amount":250,"from":"EUR","to":"CHF","rate":0.92"#,
            &["230.00 CHF", "250 CHF are 271.74 EUR"],
        ),
        (
            "date-plus",
            r#""amount":100,"unit":"Days""#,
            &["Saturday, 2027-04-03", "Calendar week: 13", "in 100 days"],
        ),
        (
            "date-plus",
            r#""from":"2026-01-31","amount":1.5,"unit":"Years""#,
            &["Saturday, 2027-07-31", "in 219 days"],
        ),
        (
            "date-plus",
            r#""from":"2026-01-31","amount":1,"unit":"Months""#,
            &["Saturday, 2026-02-28"],
        ),
        (
            "date-plus",
            r#""from":"2027-01-01""#,
            &["Friday, 2027-01-01", "Calendar week: 53"],
        ),
        (
            "days-between",
            r#""to":"2027-03-01""#,
            &[
                "67 days",
                "9 weeks and 4 days",
                "Friday: 47 days",
                "Weekend: 20 days",
            ],
        ),
        (
            "discount",
            r#""price":120,"percent":25,"extra":10"#,
            &["81.00", "You save: 39.00", "32.5 %"],
        ),
        (
            "drink-water",
            r#""goal":2500,"glass":300,"glasses":4"#,
            &["1200 ml", "1300 ml to go, that is 5 glasses."],
        ),
        (
            "garden-soil",
            r#""length":180,"width":80,"depth":40,"beds":2,"bag":45"#,
            &["26 bags", "Liters: 1152"],
        ),
        (
            "grades",
            r#""target":2,"grades":[{"name":"A","grade":3,"counts":2},{"name":"B","grade":1.5,"counts":1}]"#,
            &["2.50", "has to be 0.50."],
        ),
        (
            "length",
            r#""amount":26.2,"from":"miles","to":"km""#,
            &["42.165 km"],
        ),
        (
            "length",
            r#""amount":5,"inches":11,"from":"feet","to":"cm""#,
            &["180.34 cm", "5 feet and 11 inches"],
        ),
        (
            "loan",
            r#""amount":200000,"rate":4,"years":30"#,
            &[
                "954.83",
                "Payments: 360",
                "total: 343739.01",
                "total: 143739.01",
            ],
        ),
        (
            "loan",
            r#""amount":1200,"rate":0,"years":1"#,
            &["100.00", "Interest in total: 0.00"],
        ),
        (
            "percent",
            r#""kind":"What percent","first":12,"second":80"#,
            &["15 %"],
        ),
        (
            "percent",
            r#""kind":"Change","first":80,"second":60"#,
            &["-25 %", "25 % less"],
        ),
        (
            "power-cost",
            r#""watts":150,"hours":5,"days":200,"price":0.4"#,
            &["60.00", "A month: 5.00", "Energy: 150 kWh a year"],
        ),
        (
            "recipe",
            r#""before":4,"after":6,"ingredients":[{"name":"Flour","amount":250,"unit":"g"}]"#,
            &["For 6 people", "375"],
        ),
        (
            "rule-of-three",
            r#""first":4,"result":6,"wanted":3,"thing":"workers","unit":"hours","kind":"More gives less""#,
            &["8 hours"],
        ),
        (
            "running-pace",
            r#""distance":21.0975,"mins":105,"secs":30"#,
            &["5:00 /km", "Speed: 12.0 km/h", "Pace per mile: 8:0"],
        ),
        (
            "savings",
            r#""start":5000,"monthly":150,"rate":2,"years":20"#,
            &["51564.48", "Paid in: 41000.00", "Interest: 10564.48"],
        ),
        (
            "savings-goal",
            r#""goal":2000,"have":350,"monthly":120"#,
            &["14 months", "Still missing: 1650.00", "137.50 each month"],
        ),
        (
            "shapes",
            r#""shape":"Cone","a":3,"b":4,"unit":"cm""#,
            &["37.699 cm³", "75.398 cm²"],
        ),
        (
            "shapes",
            r#""shape":"Circle","a":5,"unit":"m""#,
            &["78.54 m²", "Perimeter: 31.416 m"],
        ),
        (
            "shared-costs",
            r#""people":[{"name":"Ann","paid":60},{"name":"Ben","paid":0},{"name":"Cem","paid":15}]"#,
            &["25.00 each", "Total: 75.00"],
        ),
        (
            "shopping-sum",
            r#""budget":20,"items":[{"name":"Tea","price":2.49,"pieces":3},{"name":"Rice","price":1.99,"pieces":1}]"#,
            &["9.46", "10.54 left"],
        ),
        (
            "temperature",
            r#""degrees":350,"unit":"Fahrenheit""#,
            &["176.7 °C", "gas oven, this is about mark 4."],
        ),
        (
            "timesheet",
            r#""target":20,"shifts":[{"day":"Mon","start":8.45,"end":17.15,"pause":45},{"day":"Tue","start":22,"end":6,"pause":30}]"#,
            &["15:15", "4 h 45 min left of 20 hours"],
        ),
        (
            "tip",
            r#""bill":86.4,"percent":35,"people":60"#,
            &["1.94 each", "Tip: 30.24", "Total: 116.64"],
        ),
        (
            "transpose",
            r#""from":"G","to":"B""#,
            &[
                "4 semitones up",
                "fret 8",
                "C | E",
                "Am | C#m",
                "F#dim | A#dim",
            ],
        ),
        (
            "transpose",
            r#""from":"C","to":"Bb""#,
            &["2 semitones down", "F | Eb", "Dm | Cm"],
        ),
        (
            "transpose",
            r#""from":"B","to":"F#""#,
            &["C#m | G#m", "A#dim | E#dim"],
        ),
        (
            "trip-fuel",
            r#""distance":480,"back":true,"use":6.8,"price":1.79,"people":3"#,
            &[
                "38.95 each",
                "All together: 116.85",
                "65.3 liters for 960 km",
            ],
        ),
        (
            "unit-price",
            r#""unit":"ml","packs":[{"name":"Can","price":0.99,"amount":330},{"name":"Bottle","price":1.8,"amount":1500}]"#,
            &["Bottle", "1.20 per liter"],
        ),
        (
            "vat",
            r#""amount":250,"rate":7,"kind":"With tax""#,
            &["233.64", "Tax: 16.36"],
        ),
        (
            "volume",
            r#""amount":5,"from":"US gallons","to":"liters""#,
            &["18.927 liters"],
        ),
        (
            "volume",
            r#""amount":1,"from":"UK pints","to":"ml""#,
            &["568.261 ml"],
        ),
        (
            "wage",
            r#""pay":25,"per":"Hour","hours":30"#,
            &["3250.00", "Year: 39000.00"],
        ),
        (
            "wage",
            r#""pay":60000,"per":"Year","hours":40"#,
            &["28.85", "Week: 1153.85"],
        ),
        (
            "wage",
            r#""pay":200,"per":"Day","hours":40,"days":5"#,
            &["25.00", "Month: 4333.33"],
        ),
        (
            "wage",
            r#""pay":900,"per":"Week","hours":40"#,
            &["22.50", "Month: 3900.00"],
        ),
        (
            "wall-paint",
            r#""length":4.2,"width":3.6,"height":2.5,"openings":3,"coats":2,"cover":8,"ceiling":true"#,
            &["12.8 liters", "51.1 m², painted 2 times"],
        ),
        (
            "weight",
            r#""amount":250,"from":"g","to":"ounces""#,
            &["8.818 ounces"],
        ),
        (
            "weight",
            r#""amount":11,"from":"stone","to":"kg""#,
            &["69.853 kg"],
        ),
        (
            "work-day",
            r#""hour":8,"minute":15,"hours":7.5,"pause":45"#,
            &["16:30", "1 h 26 min to go"],
        ),
    ] {
        let shown = shown(&open(id, values));
        for part in expected {
            if !shown.contains(part) {
                wrong.push(format!(
                    "{id} {values}: no {part} in
{shown}"
                ));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{}",
        wrong.join(
            "

"
        )
    );
}

fn button(nodes: &[Node], name: &str) -> Id {
    let mut found = None;
    walk(nodes, &mut |node| {
        if matches!(&node.what, Shown::Button { label, .. } if label == name) {
            found = Some(node.id);
        }
    });
    found.expect(name)
}

#[test]
fn the_calculator_calculates() {
    for (pressed, expected) in [
        ("12+30=", "42"),
        ("2+3×4=", "20"),
        ("9√", "3"),
        ("9√5", "5"),
        ("9√+1=", "4"),
        ("50%7", "7"),
        ("200+10%=", "220"),
        ("80×25%=", "20"),
        ("9√.5+1=", "1.5"),
        ("1÷4=", "0.25"),
        ("7-9=", "-2"),
        ("5±+8=", "3"),
        ("5±7", "-57"),
        ("1.5.5", "1.55"),
        ("8+2=3", "3"),
        ("8+2=+5=", "15"),
        ("8+2C4", "4"),
        ("0.1+0.2=", "0.3"),
    ] {
        let mut made = open("calculator", "");
        for key in pressed.chars() {
            let id = button(&made.tree(), &key.to_string());
            made.handle(Event::Press(id));
        }
        let shown = shown(&made);
        let result = shown.lines().nth(1);
        assert_eq!(result, Some(expected), "{pressed}\n{shown}");
    }
}
