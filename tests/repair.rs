use ternary_curriculum::*;

fn one(rule: ProgressionRule, max: usize) -> CurriculumTrainer {
    let mut c = Curriculum::new("c").with_progression(rule);
    c.add_lesson(Lesson::new(0, 0.1).with_max_attempts(max));
    CurriculumTrainer::new(c)
}

#[test]
fn difficulty_falls_when_mastery_is_low() {
    let mut s = DifficultySchedule::adaptive(0.0, 1.0, 10);
    for _ in 0..4 {
        s.update_mastery(1.0).unwrap();
    }
    assert!((s.difficulty_at(0) - 0.4).abs() < 1e-12);
    s.update_mastery(0.5).unwrap();
    assert!((s.difficulty_at(0) - 0.4).abs() < 1e-12);
    for _ in 0..30 {
        s.update_mastery(0.0).unwrap();
    }
    assert_eq!(s.difficulty_at(0), 0.0);
    assert!(s.update_mastery(f64::NAN).is_err());
}

#[test]
fn an_agent_that_never_scores_gets_no_harder_lessons() {
    let mut s = DifficultySchedule::adaptive(0.2, 1.0, 5);
    let r = one(ProgressionRule::PassOnce, 1)
        .train_with_schedule(&mut s, |_, _| 0.0)
        .unwrap();
    assert_eq!(r.mastery.mastered_count(), 0);
    assert_eq!(s.difficulty_at(0), 0.2);
}

#[test]
fn inverted_bounds_do_not_panic() {
    let mut s = DifficultySchedule::adaptive(1.0, 0.0, 10);
    s.update_mastery(0.9).unwrap();
    assert!((s.difficulty_at(0) - 0.9).abs() < 1e-12);
}

#[test]
fn progression_rules_match_a_plain_scan() {
    let mut x = 5u64;
    for _ in 0..500 {
        let scores: Vec<f64> = (0..10)
            .map(|_| {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
                ((x >> 33) % 11) as f64 / 10.0
            })
            .collect();
        for rule in [
            ProgressionRule::PassOnce,
            ProgressionRule::ConsecutivePasses(3),
            ProgressionRule::AverageScore,
        ] {
            let expect = (1..=10).find(|&k| match rule {
                ProgressionRule::PassOnce => scores[k - 1] >= 0.7,
                ProgressionRule::ConsecutivePasses(n) => {
                    k >= n && scores[k - n..k].iter().all(|&s| s >= 0.7)
                }
                ProgressionRule::AverageScore => scores[..k].iter().sum::<f64>() / k as f64 >= 0.7,
            });
            let r = one(rule, 10).train(|_, s| scores[s.attempt]).unwrap();
            assert_eq!(r.lesson_states[0].attempt, expect.unwrap_or(10));
            assert_eq!(r.lesson_states[0].passed, expect.is_some());
        }
    }
}

#[test]
fn impossible_input_is_an_error() {
    let rule = ProgressionRule::PassOnce;
    assert!(one(rule.clone(), 0).train(|_, _| 1.0).is_err());
    assert!(one(rule.clone(), usize::MAX).train(|_, _| 0.0).is_err());
    assert!(one(rule, 3).train(|_, _| f64::NAN).is_err());
    let huge = DifficultySchedule::linear(0.0, 1.0, usize::MAX);
    assert!(Curriculum::from_schedule("h", &huge).is_err());
    let mixed = DifficultySchedule::exponential(-1.0, 1.0, 4);
    assert!(Curriculum::from_schedule("m", &mixed).is_err());
    let mut t = MasteryTracker::new(1);
    assert!(t.record_attempt(1, 0.5, &Lesson::new(1, 0.1)).is_err());
    assert_eq!(t.status(1), None);
}

#[test]
fn best_score_and_mastery_are_kept() {
    let mut t = MasteryTracker::new(1);
    let l = Lesson::new(0, 0.1).with_success_threshold(-1.0);
    let mut s = LessonState::new();
    s.record(-3.0);
    assert_eq!(s.best_score(), -3.0);
    assert_eq!(t.record_attempt(0, -0.5, &l), Ok(true));
    assert_eq!(t.record_attempt(0, -2.0, &l), Ok(true));
    assert_eq!(t.mastered_count(), 1);
}
