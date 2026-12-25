use std::collections::HashMap;
use std::fs;
use std::path::Path;

use knockon_engine::{Cancel, CodeEngine, Declaration, Position, Role, Version};

use crate::support::{copy, expected, labels, position_of, root, short, start_in, strings};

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
    let again = engine.declarations_in(&texts[1..], &Cancel::default());
    assert_eq!(named(&again.unwrap()[0], "View").lines, 1..2);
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

#[test]
fn labelled_usages_are_found_in_another_version() {
    let engine = start_in(&root());
    for label in expected("usages") {
        let name = label["symbol"].as_str().unwrap();
        let declaration = label["declaration"].as_str().unwrap();
        let mut place = position_of(name, declaration);
        // Nothing on disk has these lines, and wide letters count as two.
        let text = fs::read_to_string(&place.file).unwrap();
        let version = Version {
            texts: HashMap::from([(place.file.clone(), format!("/* 😀 */\n\n{text}"))]),
            ..Version::default()
        };
        place.line += 2;
        let among = [place.file.clone()];
        let found = engine.usages_in(&version, &[place.clone()], &among, &Cancel::default());
        let places = found.unwrap().remove(0).into_iter().map(|mut usage| {
            usage.line -= if usage.file == place.file { 2 } else { 0 };
            short(&root(), &usage)
        });
        let mut found: Vec<_> = places.collect();
        found.sort();
        found.dedup();
        let mut wanted = strings(&label["usages"]);
        wanted.push(declaration.to_owned());
        wanted.sort();
        assert_eq!(found, wanted, "{name}");
    }
}

#[test]
fn types_differ_between_versions() {
    let root = copy("old-types");
    let engine = start_in(&root);
    let file = root.join("src/common/money.ts");
    let place = Position {
        file: file.clone(),
        line: 1,
        column: 17,
    };
    let text = fs::read_to_string(&file).unwrap();
    let types = |text: String| {
        let version = Version {
            texts: HashMap::from([(file.clone(), text)]),
            ..Version::default()
        };
        let found = engine.types_in(&version, std::slice::from_ref(&place), &Cancel::default());
        found.unwrap().remove(0).unwrap()
    };
    let now = "(amount: number, currency?: string) => string";
    assert_eq!(types(text.clone()), now);
    assert_eq!(types(text.replace("return `", "return `is ")), now);
    let changed = types(text.replace("'RWF'): string", "1)"));
    assert_eq!(changed, "(amount: number, currency?: number) => string");
}

#[test]
fn a_version_that_only_differs_elsewhere_keeps_old_errors() {
    let root = copy("elsewhere");
    for (folder, text) in [
        ("one", "export const a = 1;\n"),
        ("two", "export const b: string = 1;\n"),
    ] {
        fs::create_dir_all(root.join(folder)).unwrap();
        fs::write(root.join(folder).join("tsconfig.json"), "{}").unwrap();
        fs::write(root.join(folder).join("index.ts"), text).unwrap();
    }
    let engine = start_in(&root);
    let version = Version {
        texts: HashMap::from([(
            root.join("one/index.ts"),
            "export const a = 2;\n".to_owned(),
        )]),
        ..Version::default()
    };
    let files = [root.join("two/index.ts")];
    let found = engine.problems_in(&version, &files, &Cancel::default());
    assert_eq!(labels(&root, &found.unwrap()), ["two/index.ts:1 TS2322"]);
}
