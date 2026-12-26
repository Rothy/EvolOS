//! Plays with the programs of the example views.

use evolos_script::{
    Budget, EVENT_STEPS, Expression, Fault, Host, Machine, Program, Statements, Value, json,
};

const SOLITAIRE: &str = include_str!("../../parts/examples/solitaire.txt");
const TASKS: &str = include_str!("../../parts/examples/tasks.txt");

/// Knows the time, and lets a second pass with every question.
struct Clock(f64);

impl Host for Clock {
    fn abilities(&self) -> &[&str] {
        &["time"]
    }

    fn call(&mut self, ability: &str, function: &str, _: &[Value]) -> Result<Value, String> {
        assert_eq!((ability, function), ("time", "now"));
        self.0 += 1.0;
        Ok(Value::new_object(vec![(
            "stamp".into(),
            Value::Number(self.0),
        )]))
    }

    fn seed(&mut self) -> u64 {
        7
    }
}

struct View(Machine);

impl View {
    fn new(text: &str) -> Self {
        let text = text.replace("\r\n", "\n");
        let section = |kind: &str| {
            let start = text.find(&format!("=== {kind}\n")).expect(kind);
            let start = start + kind.len() + 5;
            let end = text[start..].find("\n=== ").map(|end| start + end);
            &text[start..end.unwrap_or(text.len())]
        };
        // The model wrote two brackets too much in one of them.
        let view = section("view");
        let view = json::read(view).or_else(|_| json::read(&view[..view.len() - 2]));
        let view = view.unwrap();
        let values = view.get("values").unwrap().value();
        let values = values.as_object().unwrap().entries();
        let program = Program::read(section("processes")).unwrap();
        assert!(program.parts().iter().all(|part| part.line > 0));
        let mut budget = Budget::new(EVENT_STEPS);
        let machine = Machine::new(&program, values, Box::new(Clock(1000.0)), &mut budget);
        View(machine.unwrap())
    }

    fn run(&mut self, text: &str) {
        self.tries(text).unwrap();
    }

    fn tries(&mut self, text: &str) -> Result<(), Fault> {
        let what = Statements::read(text, &[]).unwrap();
        self.0.run(&what, &[], &mut Budget::new(EVENT_STEPS))
    }

    fn value(&mut self, text: &str) -> Value {
        let what = Expression::read(text, &[]).unwrap();
        self.0
            .value(&what, &[], &mut Budget::new(EVENT_STEPS))
            .unwrap()
    }

    fn text(&mut self, text: &str) -> String {
        self.value(text).text()
    }
}

const CARDS: &str = "[stock, waste, ...foundations, ...tableau].flat().map(card => card.id)";

#[test]
fn solitaire_can_be_played() {
    let mut view = View::new(SOLITAIRE);
    assert_eq!(view.text("stock.length"), "0");
    view.run("newGame()");
    assert_eq!(view.text("stock.length"), "24");
    let lengths = "tableau.map(pile => pile.length).join()";
    assert_eq!(view.text(lengths), "1,2,3,4,5,6,7");
    assert_eq!(view.text("tableau.every(pile => pile.at(-1).up)"), "true");
    let begin = view.0.snapshot();
    assert!(!view.0.changed(&begin));

    view.run("drawCard()");
    assert!(view.0.changed(&begin));
    assert_eq!(view.text("waste.length + '/' + stock.length"), "1/23");
    assert_eq!(view.text("message"), "1 Karte aufgedeckt.");
    view.run("undo()");
    assert_eq!(view.text("waste.length + '/' + stock.length"), "0/24");

    for round in 0..300 {
        view.run("autoFoundation(); hint()");
        let target = "[0, 1, 2, 3, 4, 5, 6].findIndex(t => canMove(selected, 'tableau', t))";
        match view.text(&format!("selected && {target}")).as_str() {
            "null" | "-1" => view.run("drawCard()"),
            pile => view.run(&format!(
                "pressCard('tableau', {pile}, tableau[{pile}].length - 1)"
            )),
        }
        if round % 50 == 0 {
            view.run("drawMode = '3 Karten'; drawModeChanged(); tick()");
        }
        let count = view.text(&format!("new Set({CARDS}).size + '/' + {CARDS}.length"));
        assert_eq!(count, "52/52");
        view.text("cardY(6, tableau[6].length)");
    }
    assert!(view.value("moves").number() > 100.0);
    assert!(view.text("clock()").starts_with("00:"));

    view.0.restore(&begin);
    assert!(!view.0.changed(&begin));
    assert_eq!(view.text(lengths), "1,2,3,4,5,6,7");
    view.run("drawCard()");
    assert_eq!(view.text("waste.length"), "1");
}

#[test]
fn solitaire_can_be_won() {
    let mut view = View::new(SOLITAIRE);
    view.run(
        "newGame(); stock = []; tableau = tableau.map(() => []);
        foundations = SUITS.map((_, suit) => Array.from({ length: suit ? 13 : 12 },
            (_, i) => ({ id: suit * 13 + i + 1, suit, rank: i + 1, up: true })));
        waste = [{ id: 13, suit: 0, rank: 13, up: true }]; dropOnFoundation({ zone: 'waste', \
         pile: 0, index: 0 }, 0, 11)",
    );
    assert_eq!(view.text("won"), "true");
    let message = "Geschafft! 1 Züge, 10 Punkte und 00:00 Spielzeit.";
    assert_eq!(view.text("message"), message);
}

#[test]
fn tasks_can_be_moved() {
    let mut view = View::new(TASKS);
    view.run("draft = '  New one '; addTask()");
    assert_eq!(
        view.text("tasks.todo.map(task => task.id).join()"),
        "1,2,3,6"
    );
    assert_eq!(view.text("selectedTitle()"), "Ausgewählt: New one");
    view.run("moveTask({ from: 'todo', id: 1 }, 'done', 0)");
    assert_eq!(view.text("tasks.done.map(task => task.id).join()"), "1,5");
    view.run("moveSelected(-1)");
    assert_eq!(view.text("tasks.progress.map(t => t.id).join()"), "1,4");
    view.run("deleteSelected()");
    assert_eq!(view.text("selected"), "null");
    let values = view.0.values();
    assert_eq!(values[0].0, "draft");
    assert_eq!(values.len(), 7);
    let fault = view.tries("removeTask()").err();
    assert_eq!(fault, None);
    let fault = view
        .tries("selected = { from: 'todo' }; clip()")
        .unwrap_err();
    assert_eq!(fault.function, "clip");
    assert_eq!(
        fault.text,
        "Cannot read length of text, which is undefined."
    );
    let lines: Vec<&str> = TASKS.lines().collect();
    let start = lines
        .iter()
        .position(|line| *line == "=== processes")
        .unwrap();
    assert!(lines[start + fault.line as usize].contains("text.length > length"));
}
