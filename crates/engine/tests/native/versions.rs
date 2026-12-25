use std::collections::HashMap;
use std::fs;
use std::path::Path;

use knockon_engine::{Cancel, CodeEngine, Declaration, Role, Version};

use crate::support::{copy, labels, root, start_in};

fn named<'a>(found: &'a [Declaration], name: &str) -> &'a Declaration {
    let mut found = found.iter();
    found.find(|found| found.symbol.name == name).unwrap()
}

#[test]
fn declarations_span_from_the_decorator_to_the_closing_brace() {
    let engine = start_in(&root());
    let controller = root().join("src/modules/users/controllers/users.ts");
    let text = fs::read_to_string(&controller).unwrap();
    let found = engine
        .declarations(&controller, &Cancel::default())
        .unwrap();
    let line_of = |wanted: &str| {
        let index = text.lines().position(|line| line.contains(wanted));
        u32::try_from(index.unwrap()).unwrap() + 1
    };
    let class = named(&found, "UsersController");
    let last = u32::try_from(text.lines().count()).unwrap();
    assert_eq!(class.lines, line_of("@Controller")..last + 1);
    let method = named(&found, "findOne");
    assert_eq!(method.lines.start, line_of("@Get("));
    assert!(method.lines.contains(&method.symbol.line));

    let specs = root().join("test/orders.spec.ts");
    let found = engine.declarations(&specs, &Cancel::default()).unwrap();
    let tests: Vec<_> = found
        .iter()
        .filter(|found| found.role == Role::Test)
        .collect();
    assert_eq!(tests.len(), 2);
    assert_eq!(tests[1].symbol.name, "it('charges the email of the user')");
}

#[test]
fn texts_are_read_without_becoming_part_of_the_project() {
    let engine = start_in(&root());
    let texts = [
        (
            Path::new("a.ts"),
            "export class GoneClass {\n  gone() {}\n}\n",
        ),
        (Path::new("b.tsx"), "export const View = () => <b>hi</b>;\n"),
    ];
    let found = engine.declarations_in(&texts, &Cancel::default()).unwrap();
    assert_eq!(named(&found[0], "gone").lines, 2..3);
    assert_eq!(named(&found[1], "View").lines, 1..2);
    let symbols = engine.symbols("GoneClass", &Cancel::default()).unwrap();
    assert!(symbols.symbols.is_empty());
}

#[test]
fn another_version_has_its_own_errors_and_touches_nothing() {
    let root = copy("other-version");
    let engine = start_in(&root);
    let entity = root.join("src/modules/users/entities/user.ts");
    let service = root.join("src/modules/users/services/users.ts");
    let text = fs::read_to_string(&entity).unwrap();
    let renamed = text.replace("email: string", "address: string");
    let version = Version {
        texts: HashMap::from([(entity.clone(), renamed)]),
        ..Version::default()
    };
    let files = [entity.clone(), service.clone()];
    let check = |version: &Version| {
        let found = engine.problems_in(version, &files, &Cancel::default());
        labels(&root, &found.unwrap())
    };
    let expected = ["11 TS2741", "12 TS2741", "22 TS2339"]
        .map(|label| format!("src/modules/users/services/users.ts:{label}"));
    assert_eq!(check(&version), expected);
    assert_eq!(check(&Version::default()), [""; 0]);
    let now = engine.problems(&service, &Cancel::default()).unwrap();
    assert_eq!(now, []);

    // A file that wasn't there yet.
    let version = Version {
        missing: vec![entity.clone()],
        ..Version::default()
    };
    let found = check(&version);
    assert!(found[0].ends_with("users.ts:3 TS2307"), "{found:?}");
    assert_eq!(fs::read_to_string(&entity).unwrap(), text);
}
