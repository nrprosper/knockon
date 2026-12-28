use knockon_engine::{Cancel, CodeEngine, Position};

use crate::support::{expected, position_of, root, short, start_in, strings};

#[test]
fn a_definition_is_the_original_declaration() {
    let engine = start_in(&root());
    for entry in expected("definitions") {
        let (place, name) = entry["at"].as_str().unwrap().split_once(' ').unwrap();
        let found = engine
            .definition(&position_of(name, place), &Cancel::default())
            .unwrap();
        let found: Vec<_> = found.iter().map(|place| short(&root(), place)).collect();
        assert_eq!(
            found,
            [entry["goes_to"].as_str().unwrap()],
            "{name} at {place}"
        );
    }
}

#[test]
fn finds_who_implements_an_interface() {
    let engine = start_in(&root());
    let mut checked = 0;
    for entry in expected("usages") {
        if entry["implementations"].is_null() {
            continue;
        }
        checked += 1;
        let position = position_of(
            entry["symbol"].as_str().unwrap(),
            entry["declaration"].as_str().unwrap(),
        );
        let found = engine
            .implementations(&position, &Cancel::default())
            .unwrap();
        let found: Vec<_> = found.iter().map(|place| short(&root(), place)).collect();
        assert_eq!(found, strings(&entry["implementations"]));
    }
    assert!(checked > 0);
}

#[test]
fn describes_a_symbol_with_its_type() {
    let engine = start_in(&root());
    let charge = position_of("charge", "src/modules/orders/services/orders.ts:19");
    let text = engine.describe(&charge, &Cancel::default()).unwrap();
    assert_eq!(
        text.unwrap(),
        "(method) PaymentGateway.charge(email: string, amount: number): Receipt"
    );

    let decorator = Position {
        file: root().join("src/modules/users/services/users.ts"),
        line: 1,
        column: 10,
    };
    let text = engine.describe(&decorator, &Cancel::default()).unwrap();
    let start = "(alias) function Injectable(options?: InjectableOptions): ClassDecorator\n\nDecorator that marks a class as a provider.";
    assert!(text.unwrap().starts_with(start));

    let blank = Position {
        line: 6,
        column: 1,
        ..charge
    };
    assert_eq!(engine.describe(&blank, &Cancel::default()).unwrap(), None);
    assert!(
        engine
            .definition(&blank, &Cancel::default())
            .unwrap()
            .is_empty()
    );
}
