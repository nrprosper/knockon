use crate::support::{Sample, notes, refusal, text_of};

const USER: &str = "import { limit } from './limit';\nexport class User { max = limit; }\n";
const TEST: &str = "\
declare const jest: { mock(path: string, factory?: () => object): void; requireActual(path: string): unknown };
import { User } from '../lib/user';
jest.mock('../lib/user');
jest.mock('../lib/user', () => ({}));
const real = jest.requireActual('../lib/user');
const later = () => import('../lib/user');
const other = '../lib/user';
void [User, real, later, other];
";

fn sample(name: &str) -> Sample {
    let files = [
        ("package.json", r#"{ "main": "src/lib/user.js" }"#),
        ("src/lib/user.ts", USER),
        ("src/lib/limit.ts", "export const limit = 1;\n"),
        ("src/test/user.spec.ts", TEST),
        (
            "src/test/mocks.spec.ts",
            "declare const vi: { mock(path: string): void };\nvi.mock('../lib/user.js');\nexport {};\n",
        ),
    ];
    Sample::with(name, &files)
}

#[test]
fn paths_that_the_engine_leaves_out_follow_too() {
    let sample = sample("move-mocks");
    let plan = sample
        .move_file("src/lib/user.ts", "src/users/user.ts")
        .unwrap();
    let text = text_of(&plan, "user.spec.ts");
    assert_eq!(text.matches("'../users/user'").count(), 5, "{text}");
    // A string that nothing loads can be anything.
    assert!(text.contains("const other = '../lib/user';"));
    assert!(text_of(&plan, "mocks.spec.ts").contains("vi.mock('../users/user.js')"));
    assert!(text_of(&plan, "lib/user.ts").starts_with("import { limit } from '../lib/limit';"));
    assert_eq!(sample.errors(&plan), [""; 0]);
    assert_eq!(notes(&plan), ["package.json:1 still says src/lib/user"]);
    let patch = plan.patch(&sample.root);
    assert!(
        patch.contains("rename from src/lib/user.ts\nrename to src/users/user.ts\n"),
        "{patch}"
    );
}

#[test]
fn a_moved_test_still_finds_what_it_mocks() {
    let sample = sample("move-test");
    let plan = sample
        .move_file("src/test/user.spec.ts", "src/lib/user.spec.ts")
        .unwrap();
    let text = text_of(&plan, "user.spec.ts");
    assert_eq!(text.matches("'./user'").count(), 5, "{text}");
    assert_eq!(sample.errors(&plan), [""; 0]);
}

#[test]
fn a_folder_moves_with_everything_in_it() {
    let sample = sample("move-folder");
    sample.write("src/lib/logo.svg", "<svg/>");
    let before = sample.files();
    let plan = sample.move_file("src/lib", "packages/core/lib").unwrap();
    // Paths between the files of the folder stay as they are.
    assert!(
        plan.files
            .iter()
            .all(|change| !change.path.ends_with("lib/user.ts"))
    );
    assert_eq!(sample.errors(&plan), [""; 0]);
    sample.apply(&plan).unwrap();
    assert_eq!(sample.read("packages/core/lib/logo.svg"), "<svg/>");
    assert_eq!(sample.read("packages/core/lib/user.ts"), USER);
    assert!(!sample.root.join("src/lib").exists());
    sample.apply(&sample.history.undo().unwrap()).unwrap();
    // Also the folders that were made for it are gone again.
    assert_eq!(sample.files(), before);
}

#[test]
fn an_index_is_found_without_its_name() {
    let test = "declare const jest: { mock(path: string): void };\njest.mock('..');\nexport {};\n";
    let files = [
        ("src/lib/index.ts", "export const limit = 1;\n"),
        ("src/lib/test/limit.spec.ts", test),
    ];
    let sample = Sample::with("move-index", &files);
    let plan = sample.move_file("src/lib/index.ts", "src/all.ts").unwrap();
    let text = text_of(&plan, "limit.spec.ts");
    assert!(text.contains("jest.mock('../../all')"), "{text}");
}

#[test]
fn some_moves_are_refused() {
    let sample = sample("move-refused");
    let refused = |from: &str, to: &str| refusal(sample.move_file(from, to));
    assert!(refused("src/lib/user.ts", "src/lib/limit.ts").contains("already exists"));
    assert!(refused("src/lib/user.ts", "src/lib").contains("already there"));
    assert!(refused("src/lib/user.ts", "../user.ts").contains("own code"));
    assert!(refused("src/lib/user.ts", "node_modules/user.ts").contains("own code"));
    assert!(refused("src/lib/user.ts", "src/lib/user.js").contains("same ending"));
    assert!(refused("src/lib", "src/lib/deep").contains("into itself"));
    assert!(refused("src/nothing.ts", "src/a.ts").contains("can't be moved"));
    sample.write("src/app/tsconfig.json", "{}");
    assert!(refused("src/app", "src/web").contains("project of its own"));
}
