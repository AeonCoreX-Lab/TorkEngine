//! Example: play the bundled gate fixture with a scripted choice path
//! (ask about the road, then pay the toll) and print the transcript.
//! Run: cargo run --release --example play

use tork_narrative::Story;

fn main() {
    let json = include_str!("../fixtures/gate.json");
    let mut story = Story::from_json(json).unwrap();
    let mut scripted_choices = vec![1usize, 0].into_iter();
    loop {
        while story.can_continue() {
            let line = story.continue_line().unwrap();
            if !line.is_empty() {
                println!("{line}");
            }
            if !story.current_tags().is_empty() {
                println!("  [tags: {}]", story.current_tags().join(", "));
            }
        }
        let choices = story.current_choices();
        if choices.is_empty() {
            break;
        }
        for choice in &choices {
            println!("  {}. {}", choice.index + 1, choice.text);
        }
        let pick = scripted_choices.next().unwrap_or(0);
        println!("> {}", choices[pick].text);
        story.choose_choice_index(pick).unwrap();
    }
    println!("coins left: {:?}", story.get_variable("coins"));
    assert!(story.ended());
    println!("PLAY_OK");
}
