use tork_narrative::{NarrativeError, Story, Value};

const GATE: &str = include_str!("../fixtures/gate.json");

fn play_to_choices(story: &mut Story) -> Vec<String> {
    let mut lines = Vec::new();
    while story.can_continue() {
        lines.push(story.continue_line().unwrap());
    }
    lines
}

#[test]
fn intro_lines_tags_and_variable_output() {
    let mut story = Story::from_json(GATE).unwrap();
    assert_eq!(story.ink_version(), 21);
    assert_eq!(story.continue_line().unwrap(), "The gate creaks.");
    assert_eq!(story.current_tags(), ["location:gate"]);
    assert_eq!(story.continue_line().unwrap(), "You have 3 coins.");
    // Choices are collected as soon as the line before them returns.
    assert!(!story.can_continue());
    let texts: Vec<String> = story
        .current_choices()
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(texts, ["Pay the toll", "Ask about the road", "Walk away"]);
    assert_eq!(story.get_variable("coins"), Some(&Value::Int(3)));
}

#[test]
fn conditional_choice_hidden_when_condition_false() {
    let mut story = Story::from_json(GATE).unwrap();
    story.set_variable("met", Value::Bool(false));
    play_to_choices(&mut story);
    let texts: Vec<String> = story
        .current_choices()
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(texts, ["Pay the toll", "Walk away"]);
}

#[test]
fn ask_then_pay_full_playthrough() {
    let mut story = Story::from_json(GATE).unwrap();
    play_to_choices(&mut story);
    story.choose_choice_index(1).unwrap(); // Ask about the road
    let lines = play_to_choices(&mut story);
    assert_eq!(lines, ["The guard points north.", "The road forks again."]);
    // Once-only: Ask is gone on the second visit.
    let texts: Vec<String> = story
        .current_choices()
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(texts, ["Pay the toll", "Walk away"]);
    assert_eq!(story.visit_count("gate"), 2);

    story.choose_choice_index(0).unwrap(); // Pay the toll
    let lines = play_to_choices(&mut story);
    // Conditional text shown (coins 3 >= 2), assignment ran, CNT? = 2.
    assert_eq!(
        lines,
        ["The guard nods.", "Inside the walls.", "Gate visits: 2."]
    );
    assert_eq!(story.get_variable("coins"), Some(&Value::Int(1)));
    assert!(story.ended());
}

#[test]
fn conditional_text_hidden_branch() {
    let mut story = Story::from_json(GATE).unwrap();
    story.set_variable("coins", Value::Int(1));
    play_to_choices(&mut story);
    story.choose_choice_index(0).unwrap(); // Pay with only 1 coin
    let lines = play_to_choices(&mut story);
    assert!(!lines.iter().any(|l| l.contains("guard nods")));
    assert_eq!(story.get_variable("coins"), Some(&Value::Int(-1)));
    assert!(story.ended());
}

#[test]
fn walk_away_divert_and_invalid_choice() {
    let mut story = Story::from_json(GATE).unwrap();
    play_to_choices(&mut story);
    assert_eq!(
        story.choose_choice_index(9),
        Err(NarrativeError::InvalidChoice(9))
    );
    story.choose_choice_index(2).unwrap(); // Walk away
    assert_eq!(story.continue_maximally().unwrap(), "You walk away.\n");
    assert!(story.ended());
}

#[test]
fn save_and_load_mid_story() {
    let mut story = Story::from_json(GATE).unwrap();
    play_to_choices(&mut story);
    story.choose_choice_index(1).unwrap(); // Ask
    play_to_choices(&mut story);
    let saved = story.save_state();

    let mut restored = Story::from_json(GATE).unwrap();
    restored.load_state(&saved).unwrap();
    // Pending choices, once-only memory and variables all restored.
    let texts: Vec<String> = restored
        .current_choices()
        .into_iter()
        .map(|c| c.text)
        .collect();
    assert_eq!(texts, ["Pay the toll", "Walk away"]);
    restored.choose_choice_index(0).unwrap();
    let lines = play_to_choices(&mut restored);
    assert_eq!(lines.last().unwrap(), "Gate visits: 2.");
    assert_eq!(restored.get_variable("coins"), Some(&Value::Int(1)));
    assert!(restored.load_state("not json").is_err());
}

#[test]
fn invisible_default_taken_when_choices_exhausted() {
    // One once-only choice plus an invisible default; the gather loops
    // back, so the second time only the default remains.
    let json = r##"{"inkVersion":21,"root":[
        {"->":"loop"},"done",
        {"loop":[
            "ev","str","^Try","/str",{"*":".^.c-0","flg":20},
            {"*":".^.c-1","flg":8},
            {"->":".^.g-0"},"done",
            {"c-0":["^Tried.","\n",{"->":".^.^.g-0"}],
             "c-1":["^Nothing left.","\n",{"->":"END"}],
             "g-0":[{"->":"loop"}],
             "#f":5}
        ],"#f":5}
    ],"listDefs":{}}"##;
    let mut story = Story::from_json(json).unwrap();
    play_to_choices(&mut story);
    assert_eq!(story.current_choices().len(), 1);
    story.choose_choice_index(0).unwrap();
    let text = story.continue_maximally().unwrap();
    assert_eq!(text, "Tried.\nNothing left.\n");
    assert!(story.ended());
}

#[test]
fn tunnel_external_function_and_temps() {
    // Tunnel to "sub" and back, external add(2,3), temp variable.
    let json = r##"{"inkVersion":21,"root":[
        "^Before.","\n",
        {"->t->":"sub"},
        "^After: ","ev",2,3,{"x()":"add","exArgs":2},"out","/ev","^.","\n",
        {"->":"END"},
        {"sub":[
            "ev",7,{"temp=":"n"},"/ev",
            "^In tunnel ","ev",{"VAR?":"n"},"out","/ev","^.","\n",
            "->->"
        ],"#f":5}
    ],"listDefs":{}}"##;
    let mut story = Story::from_json(json).unwrap();
    story.bind_external("add", |args| {
        Value::Int(args[0].as_int().unwrap() + args[1].as_int().unwrap())
    });
    assert_eq!(
        story.continue_maximally().unwrap(),
        "Before.\nIn tunnel 7.\nAfter: 5.\n"
    );
    assert!(story.ended());
}

#[test]
fn unknown_external_and_unsupported_list_report_errors() {
    let json = r##"{"inkVersion":21,"root":[
        "ev",{"x()":"missing","exArgs":0},"/ev",{"->":"END"}
    ],"listDefs":{}}"##;
    let mut story = Story::from_json(json).unwrap();
    assert_eq!(
        story.continue_maximally(),
        Err(NarrativeError::UnknownExternal("missing".to_string()))
    );

    let json = r##"{"inkVersion":21,"root":[
        "ev",{"list":{"fruit.apple":1}},"/ev",{"->":"END"}
    ],"listDefs":{"fruit":["apple"]}}"##;
    let mut story = Story::from_json(json).unwrap();
    assert_eq!(story.list_defs(), ["fruit"]);
    assert!(matches!(
        story.continue_maximally(),
        Err(NarrativeError::Unsupported(_))
    ));
}

#[test]
fn arithmetic_glue_and_random() {
    // Glue joins lines; srnd makes rnd deterministic and in-range.
    let json = r##"{"inkVersion":21,"root":[
        "^Glued ","<>","\n","^together.","\n",
        "ev",42,{"f^":"_"},-42,{"f^":"=="},"out","/ev","^ neg.","\n",
        "ev",1234,"srnd",1,6,"rnd","out","/ev","^ rolled.","\n",
        {"->":"END"}
    ],"listDefs":{}}"##;
    let mut story = Story::from_json(json).unwrap();
    let text = story.continue_maximally().unwrap();
    assert!(text.starts_with("Gluedtogether.\n"), "got {text:?}");
    assert!(text.contains("true neg."), "got {text:?}");
    let rolled: i64 = text
        .split_whitespace()
        .find_map(|word| word.parse().ok())
        .unwrap();
    assert!((1..=6).contains(&rolled));
}

#[test]
fn parse_errors_are_reported() {
    assert!(matches!(
        Story::from_json("not json"),
        Err(NarrativeError::Parse(_))
    ));
    assert!(matches!(
        Story::from_json(r##"{"root":[]}"##),
        Err(NarrativeError::Parse(_))
    ));
    assert!(matches!(
        Story::from_json(r##"{"inkVersion":99,"root":[],"listDefs":{}}"##),
        Err(NarrativeError::Parse(_))
    ));
}
