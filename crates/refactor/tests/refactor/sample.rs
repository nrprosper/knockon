//! The answers in `expected.json` are written by hand.

use std::collections::BTreeMap;

use knockon_protocol::NewParameter;
use knockon_refactor::Plan;
use serde_json::Value;

use crate::support::{Sample, nest_sample, new_lines, notes};

fn expected(key: &str) -> Vec<Value> {
    let text = std::fs::read_to_string(nest_sample().join("expected.json")).unwrap();
    let mut expected: Value = serde_json::from_str(&text).unwrap();
    expected[key].as_array_mut().unwrap().split_off(0)
}

fn verify(sample: &Sample, plan: &Plan, label: &Value) {
    let lines: BTreeMap<String, String> = serde_json::from_value(label["lines"].clone()).unwrap();
    assert_eq!(new_lines(sample, plan), lines);
    assert_eq!(sample.errors(plan), [""; 0]);
    assert_eq!(notes(plan), [""; 0]);
    let before = sample.files();
    sample.apply(plan).unwrap();
    assert_ne!(sample.files(), before);
    sample.apply(&sample.history.undo().unwrap()).unwrap();
    assert_eq!(sample.files(), before);
}

/// The file, and a mark for the symbol on its line.
fn place(sample: &Sample, label: &Value) -> (String, String) {
    let symbol = label["symbol"].as_str().unwrap();
    let (file, line) = label["declaration"]
        .as_str()
        .unwrap()
        .split_once(':')
        .unwrap();
    let text = sample.read(file);
    let line = text
        .lines()
        .nth(line.parse::<usize>().unwrap() - 1)
        .unwrap();
    (
        file.to_owned(),
        line.replacen(symbol, &format!("|{symbol}"), 1),
    )
}

#[test]
fn renames_change_the_labelled_lines() {
    let sample = Sample::nest("sample-renames");
    for label in expected("renames") {
        let (file, mark) = place(&sample, &label);
        let plan = sample.rename(&file, &mark, label["to"].as_str().unwrap());
        verify(&sample, &plan.unwrap(), &label);
    }
}

#[test]
fn moves_change_the_labelled_lines() {
    let sample = Sample::nest("sample-moves");
    for label in expected("moves") {
        let plan = sample.move_file(
            label["from"].as_str().unwrap(),
            label["to"].as_str().unwrap(),
        );
        verify(&sample, &plan.unwrap(), &label);
    }
}

#[test]
fn signatures_change_the_labelled_lines() {
    let sample = Sample::nest("sample-signatures");
    for label in expected("signatures") {
        let (file, mark) = place(&sample, &label);
        let parameters = label["parameters"].as_array().unwrap().iter();
        let parameters = parameters.map(|parameter| NewParameter {
            from: parameter[0]
                .as_u64()
                .map(|from| u32::try_from(from).unwrap()),
            text: parameter[1].as_str().unwrap().to_owned(),
            argument: parameter[2].as_str().map(str::to_owned),
        });
        let plan = sample.change(&file, &mark, &parameters.collect::<Vec<_>>());
        verify(&sample, &plan.unwrap(), &label);
    }
}
