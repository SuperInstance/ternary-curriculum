//! Curriculum learning for ternary agents.
//!
//! This crate provides a framework for progressive training through
//! increasingly difficult lessons, with configurable difficulty schedules
//! and mastery tracking.

use std::time::{Duration, Instant};

/// Most lessons in one generated curriculum or scheduled run.
pub const MAX_LESSONS: usize = 100_000;

/// Most attempts one lesson may allow.
pub const MAX_ATTEMPTS: usize = 1_000_000;

/// Why a request was refused.
#[derive(Debug, Clone, PartialEq)]
pub enum CurriculumError {
    /// A difficulty, bound or mastery rate that cannot be used.
    InvalidSchedule,
    /// A lesson with a non-finite threshold or difficulty, or with
    /// `max_attempts` of 0 or over [`MAX_ATTEMPTS`].
    InvalidLesson { index: usize },
    /// More than [`MAX_LESSONS`] lessons.
    TooManyLessons { lessons: usize },
    /// The training function returned NaN or an infinity.
    InvalidScore { lesson: usize },
    /// No lesson at this index.
    NoSuchLesson { index: usize },
}

impl std::fmt::Display for CurriculumError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSchedule => write!(f, "invalid schedule value"),
            Self::InvalidLesson { index } => write!(f, "lesson {index} has invalid settings"),
            Self::TooManyLessons { lessons } => write!(f, "{lessons} lessons is too many"),
            Self::InvalidScore { lesson } => write!(f, "lesson {lesson}: score is not finite"),
            Self::NoSuchLesson { index } => write!(f, "no lesson {index}"),
        }
    }
}

impl std::error::Error for CurriculumError {}

// ── DifficultySchedule ──────────────────────────────────────────────────────

/// Configurable difficulty ramp strategy.
#[derive(Debug, Clone)]
pub enum DifficultySchedule {
    /// Linear interpolation from start to end over `steps` increments.
    Linear { start: f64, end: f64, steps: usize },
    /// Exponential interpolation from start to end over `steps` increments.
    Exponential { start: f64, end: f64, steps: usize },
    /// Adaptive schedule that adjusts based on mastery feedback.
    Adaptive {
        start: f64,
        end: f64,
        steps: usize,
        current: f64,
        mastery_rate: f64,
        acceleration: f64,
    },
}

impl DifficultySchedule {
    /// Create a linear schedule from `start` to `end` over `steps` increments.
    pub fn linear(start: f64, end: f64, steps: usize) -> Self {
        Self::Linear { start, end, steps }
    }

    /// Create an exponential schedule from `start` to `end` over `steps` increments.
    pub fn exponential(start: f64, end: f64, steps: usize) -> Self {
        Self::Exponential { start, end, steps }
    }

    /// Create an adaptive schedule that speeds up when mastery is high and slows down when low.
    pub fn adaptive(start: f64, end: f64, steps: usize) -> Self {
        Self::Adaptive {
            start,
            end,
            steps,
            current: start,
            mastery_rate: 0.5,
            acceleration: 1.0,
        }
    }

    /// Get the difficulty at step `i`.
    pub fn difficulty_at(&self, i: usize) -> f64 {
        match self {
            Self::Linear { start, end, steps } => {
                if *steps == 0 {
                    return *end;
                }
                let t = (i as f64) / (*steps as f64);
                start + (end - start) * t.min(1.0)
            }
            Self::Exponential { start, end, steps } => {
                if *steps == 0 {
                    return *end;
                }
                let t = ((i as f64) / (*steps as f64)).min(1.0);
                if *start == 0.0 {
                    *end * t
                } else {
                    start * (end / start).powf(t)
                }
            }
            Self::Adaptive { current, .. } => *current,
        }
    }

    /// Check the bounds: finite, and for an exponential schedule both ends
    /// nonzero with the same sign, or a start of 0 (which ramps linearly).
    pub fn validate(&self) -> Result<(), CurriculumError> {
        let ok = match *self {
            Self::Linear { start, end, .. } => start.is_finite() && end.is_finite(),
            Self::Exponential { start, end, .. } => {
                start.is_finite() && end.is_finite() && (start == 0.0 || end / start > 0.0)
            }
            Self::Adaptive {
                start,
                end,
                current,
                ..
            } => start.is_finite() && end.is_finite() && current.is_finite(),
        };
        if ok {
            Ok(())
        } else {
            Err(CurriculumError::InvalidSchedule)
        }
    }

    /// Update an adaptive schedule with the latest mastery rate (0.0–1.0).
    ///
    /// Above 0.8 the difficulty moves towards `end`, below 0.4 it moves back
    /// towards `start`, and in between it stays. Each move is
    /// `(end - start) / steps`. Other schedules do not change.
    pub fn update_mastery(&mut self, rate: f64) -> Result<(), CurriculumError> {
        self.validate()?;
        if !(0.0..=1.0).contains(&rate) {
            return Err(CurriculumError::InvalidSchedule);
        }
        if let Self::Adaptive {
            start,
            end,
            steps,
            current,
            mastery_rate,
            acceleration,
        } = self
        {
            *mastery_rate = rate;
            *acceleration = if rate > 0.8 {
                1.0
            } else if rate < 0.4 {
                -1.0
            } else {
                0.0
            };
            let step = (*end - *start) / (*steps).max(1) as f64;
            let (low, high) = (start.min(*end), start.max(*end));
            *current = (*current + step * *acceleration).clamp(low, high);
        }
        Ok(())
    }

    /// Total number of steps in this schedule.
    pub fn steps(&self) -> usize {
        match self {
            Self::Linear { steps, .. }
            | Self::Exponential { steps, .. }
            | Self::Adaptive { steps, .. } => *steps,
        }
    }
}

impl Default for DifficultySchedule {
    fn default() -> Self {
        Self::linear(0.1, 1.0, 10)
    }
}

// ── Lesson ──────────────────────────────────────────────────────────────────

/// A single lesson in the curriculum with difficulty, config, and success criteria.
#[derive(Debug, Clone)]
pub struct Lesson {
    /// Lesson index in the curriculum.
    pub index: usize,
    /// Difficulty level (0.0 to 1.0 typically).
    pub difficulty: f64,
    /// Score threshold to consider the lesson passed.
    pub success_threshold: f64,
    /// Maximum attempts before giving up or moving on.
    pub max_attempts: usize,
    /// Arbitrary environment configuration as key-value pairs.
    pub env_config: Vec<(String, String)>,
    /// Human-readable description.
    pub description: String,
}

impl Lesson {
    /// Create a new lesson with the given index and difficulty.
    pub fn new(index: usize, difficulty: f64) -> Self {
        Self {
            index,
            difficulty,
            success_threshold: 0.7,
            max_attempts: 10,
            env_config: Vec::new(),
            description: format!("Lesson {} (difficulty {:.2})", index, difficulty),
        }
    }

    /// Set the success threshold (0.0–1.0).
    pub fn with_success_threshold(mut self, threshold: f64) -> Self {
        self.success_threshold = threshold;
        self
    }

    /// Set maximum attempts.
    pub fn with_max_attempts(mut self, max: usize) -> Self {
        self.max_attempts = max;
        self
    }

    /// Add an environment config entry.
    pub fn with_env_config(mut self, key: &str, value: &str) -> Self {
        self.env_config.push((key.to_string(), value.to_string()));
        self
    }

    /// Set the description.
    pub fn with_description(mut self, desc: &str) -> Self {
        self.description = desc.to_string();
        self
    }

    /// Get an environment config value by key.
    pub fn env(&self, key: &str) -> Option<&str> {
        self.env_config
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// Check if a score meets the success threshold.
    pub fn is_passed(&self, score: f64) -> bool {
        score >= self.success_threshold
    }
}

// ── Curriculum ──────────────────────────────────────────────────────────────

/// Progression rule for how the agent moves between lessons.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum ProgressionRule {
    /// Advance after passing once.
    #[default]
    PassOnce,
    /// Advance after `n` consecutive passing scores (0 counts as 1).
    ConsecutivePasses(usize),
    /// Advance when the average of all attempts reaches the threshold.
    AverageScore,
}

/// An ordered sequence of lessons with progression rules.
#[derive(Debug, Clone)]
pub struct Curriculum {
    /// Name of this curriculum.
    pub name: String,
    /// Ordered list of lessons.
    lessons: Vec<Lesson>,
    /// How the agent progresses between lessons.
    pub progression: ProgressionRule,
}

impl Curriculum {
    /// Create a new empty curriculum.
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            lessons: Vec::new(),
            progression: ProgressionRule::default(),
        }
    }

    /// Add a lesson to the curriculum.
    pub fn add_lesson(&mut self, lesson: Lesson) {
        self.lessons.push(lesson);
    }

    /// Get the number of lessons.
    pub fn len(&self) -> usize {
        self.lessons.len()
    }

    /// Check if the curriculum is empty.
    pub fn is_empty(&self) -> bool {
        self.lessons.is_empty()
    }

    /// Get a lesson by index.
    pub fn lesson(&self, index: usize) -> Option<&Lesson> {
        self.lessons.get(index)
    }

    /// Get all lessons.
    pub fn lessons(&self) -> &[Lesson] {
        &self.lessons
    }

    /// Set the progression rule.
    pub fn with_progression(mut self, rule: ProgressionRule) -> Self {
        self.progression = rule;
        self
    }

    /// Build a curriculum from a difficulty schedule, generating one lesson per step.
    pub fn from_schedule(
        name: &str,
        schedule: &DifficultySchedule,
    ) -> Result<Self, CurriculumError> {
        schedule.validate()?;
        check_count(schedule.steps())?;
        let mut curriculum = Self::new(name);
        for i in 0..schedule.steps() {
            let difficulty = schedule.difficulty_at(i);
            let lesson = Lesson::new(i, difficulty);
            curriculum.add_lesson(lesson);
        }
        Ok(curriculum)
    }
}

fn check_count(lessons: usize) -> Result<(), CurriculumError> {
    if lessons > MAX_LESSONS {
        Err(CurriculumError::TooManyLessons { lessons })
    } else {
        Ok(())
    }
}

fn check_lesson(index: usize, lesson: &Lesson) -> Result<(), CurriculumError> {
    if lesson.success_threshold.is_finite()
        && lesson.difficulty.is_finite()
        && (1..=MAX_ATTEMPTS).contains(&lesson.max_attempts)
    {
        Ok(())
    } else {
        Err(CurriculumError::InvalidLesson { index })
    }
}

/// Attempt one lesson until the rule is met or the attempts run out.
fn run_lesson<F>(
    index: usize,
    lesson: &Lesson,
    rule: &ProgressionRule,
    tracker: &mut MasteryTracker,
    train_fn: &mut F,
) -> Result<LessonState, CurriculumError>
where
    F: FnMut(&Lesson, &LessonState) -> f64,
{
    check_lesson(index, lesson)?;
    let mut state = LessonState::new();
    let mut total = 0.0;
    let mut streak = 0usize;
    while !state.passed && state.attempt < lesson.max_attempts {
        let score = train_fn(lesson, &state);
        if !score.is_finite() {
            return Err(CurriculumError::InvalidScore { lesson: index });
        }
        state.record(score);
        total += score;
        streak = if lesson.is_passed(score) {
            streak + 1
        } else {
            0
        };
        let met = match rule {
            ProgressionRule::PassOnce => lesson.is_passed(score),
            ProgressionRule::ConsecutivePasses(n) => streak >= (*n).max(1),
            ProgressionRule::AverageScore => lesson.is_passed(total / state.attempt as f64),
        };
        state.passed = tracker.record(index, score, met, lesson.max_attempts)?;
    }
    Ok(state)
}

// ── MasteryTracker ──────────────────────────────────────────────────────────

/// Status of a single lesson in the mastery tracker.
#[derive(Debug, Clone, PartialEq)]
pub enum LessonStatus {
    /// Not yet attempted.
    NotStarted,
    /// Currently being worked on.
    InProgress { attempts: usize, best_score: f64 },
    /// Mastered (passed the success criteria).
    Mastered { attempts: usize, score: f64 },
    /// Failed (exhausted max attempts without mastery).
    Failed { attempts: usize, best_score: f64 },
}

impl LessonStatus {
    /// Is this lesson mastered?
    pub fn is_mastered(&self) -> bool {
        matches!(self, Self::Mastered { .. })
    }

    /// Is this lesson failed?
    pub fn is_failed(&self) -> bool {
        matches!(self, Self::Failed { .. })
    }

    /// Number of attempts so far.
    pub fn attempts(&self) -> usize {
        match self {
            Self::NotStarted => 0,
            Self::InProgress { attempts, .. }
            | Self::Mastered { attempts, .. }
            | Self::Failed { attempts, .. } => *attempts,
        }
    }

    /// Best score achieved.
    pub fn best_score(&self) -> f64 {
        match self {
            Self::NotStarted => 0.0,
            Self::InProgress { best_score, .. } | Self::Failed { best_score, .. } => *best_score,
            Self::Mastered { score, .. } => *score,
        }
    }
}

/// Tracks mastery status for all lessons in a curriculum.
#[derive(Debug, Clone)]
pub struct MasteryTracker {
    statuses: Vec<LessonStatus>,
}

impl MasteryTracker {
    /// Create a new tracker for `n` lessons.
    pub fn new(n: usize) -> Self {
        Self {
            statuses: vec![LessonStatus::NotStarted; n],
        }
    }

    /// Get the status of lesson `i`, or `None` if there is no such lesson.
    pub fn status(&self, index: usize) -> Option<&LessonStatus> {
        self.statuses.get(index)
    }

    /// Record an attempt on lesson `i`, passing on this score alone.
    /// Returns `true` if the lesson is mastered.
    ///
    /// [`CurriculumTrainer`] applies the curriculum's progression rule
    /// instead.
    pub fn record_attempt(
        &mut self,
        index: usize,
        score: f64,
        lesson: &Lesson,
    ) -> Result<bool, CurriculumError> {
        if !score.is_finite() {
            return Err(CurriculumError::InvalidScore { lesson: index });
        }
        self.record(index, score, lesson.is_passed(score), lesson.max_attempts)
    }

    fn record(
        &mut self,
        index: usize,
        score: f64,
        passed: bool,
        max_attempts: usize,
    ) -> Result<bool, CurriculumError> {
        let current = self
            .statuses
            .get_mut(index)
            .ok_or(CurriculumError::NoSuchLesson { index })?;
        // A mastered lesson stays mastered.
        if current.is_mastered() {
            return Ok(true);
        }
        let attempts = current.attempts().saturating_add(1);
        let best_score = match current {
            LessonStatus::NotStarted => score,
            _ => score.max(current.best_score()),
        };
        let mastered = passed && attempts <= max_attempts;
        *current = if mastered {
            LessonStatus::Mastered { attempts, score }
        } else if attempts >= max_attempts {
            LessonStatus::Failed {
                attempts,
                best_score,
            }
        } else {
            LessonStatus::InProgress {
                attempts,
                best_score,
            }
        };
        Ok(mastered)
    }

    /// Number of mastered lessons.
    pub fn mastered_count(&self) -> usize {
        self.statuses.iter().filter(|s| s.is_mastered()).count()
    }

    /// Number of failed lessons.
    pub fn failed_count(&self) -> usize {
        self.statuses.iter().filter(|s| s.is_failed()).count()
    }

    /// Mastery rate (0.0–1.0).
    pub fn mastery_rate(&self) -> f64 {
        if self.statuses.is_empty() {
            return 0.0;
        }
        self.mastered_count() as f64 / self.statuses.len() as f64
    }

    /// Lessons that need review (mastered but with low scores, or failed).
    pub fn lessons_for_review(&self, threshold: f64) -> Vec<usize> {
        self.statuses
            .iter()
            .enumerate()
            .filter_map(|(i, s)| match s {
                LessonStatus::Mastered { score, .. } if *score < threshold + 0.1 => Some(i),
                LessonStatus::Failed { .. } => Some(i),
                _ => None,
            })
            .collect()
    }

    /// Total attempts across all lessons.
    pub fn total_attempts(&self) -> usize {
        self.statuses.iter().map(|s| s.attempts()).sum()
    }

    /// Best scores across all lessons.
    pub fn best_scores(&self) -> Vec<f64> {
        self.statuses.iter().map(|s| s.best_score()).collect()
    }

    /// Average score across all lessons.
    pub fn average_score(&self) -> f64 {
        if self.statuses.is_empty() {
            return 0.0;
        }
        self.best_scores().iter().sum::<f64>() / self.statuses.len() as f64
    }

    /// All lesson statuses.
    pub fn statuses(&self) -> &[LessonStatus] {
        &self.statuses
    }
}

// ── LessonState ─────────────────────────────────────────────────────────────

/// Mutable state for a lesson being trained.
#[derive(Debug, Clone, Default)]
pub struct LessonState {
    /// Current attempt number (0-indexed).
    pub attempt: usize,
    /// Scores from each attempt.
    pub scores: Vec<f64>,
    /// Whether this lesson has been passed.
    pub passed: bool,
}

impl LessonState {
    /// Create a fresh state for a lesson.
    pub fn new() -> Self {
        Self {
            attempt: 0,
            scores: Vec::new(),
            passed: false,
        }
    }

    /// Record an attempt score.
    pub fn record(&mut self, score: f64) {
        self.scores.push(score);
        self.attempt += 1;
    }

    /// Best score so far.
    pub fn best_score(&self) -> f64 {
        self.scores.iter().copied().reduce(f64::max).unwrap_or(0.0)
    }

    /// Average score so far.
    pub fn average_score(&self) -> f64 {
        if self.scores.is_empty() {
            return 0.0;
        }
        self.scores.iter().sum::<f64>() / self.scores.len() as f64
    }

    /// Last `n` consecutive pass results.
    pub fn consecutive_passes(&self, threshold: f64) -> usize {
        let mut count = 0;
        for &score in self.scores.iter().rev() {
            if score >= threshold {
                count += 1;
            } else {
                break;
            }
        }
        count
    }
}

// ── CurriculumResult ────────────────────────────────────────────────────────

/// Structured result of curriculum training.
#[derive(Debug, Clone)]
pub struct CurriculumResult {
    /// Name of the curriculum.
    pub curriculum_name: String,
    /// Number of lessons completed (passed or failed after max attempts).
    pub lessons_completed: usize,
    /// Total number of lessons.
    pub total_lessons: usize,
    /// Mastery rate (0.0–1.0).
    pub mastery_rate: f64,
    /// Total time spent training.
    pub duration: Duration,
    /// Per-lesson states.
    pub lesson_states: Vec<LessonState>,
    /// Mastery tracker snapshot.
    pub mastery: MasteryTracker,
}

impl CurriculumResult {
    /// Number of lessons completed.
    pub fn lessons_completed(&self) -> usize {
        self.lessons_completed
    }

    /// Total lessons.
    pub fn total_lessons(&self) -> usize {
        self.total_lessons
    }

    /// Mastery rate.
    pub fn mastery_rate(&self) -> f64 {
        self.mastery_rate
    }

    /// Duration.
    pub fn duration(&self) -> Duration {
        self.duration
    }

    /// Whether the entire curriculum was mastered.
    pub fn fully_mastered(&self) -> bool {
        self.lessons_completed == self.total_lessons && self.mastery_rate >= 1.0
    }

    /// Average score across all lessons.
    pub fn average_score(&self) -> f64 {
        let total: f64 = self.lesson_states.iter().map(|s| s.best_score()).sum();
        if self.lesson_states.is_empty() {
            0.0
        } else {
            total / self.lesson_states.len() as f64
        }
    }

    /// Format a summary string.
    pub fn summary(&self) -> String {
        format!(
            "Curriculum '{}': {}/{} lessons completed, {:.1}% mastery, {:?} spent",
            self.curriculum_name,
            self.lessons_completed,
            self.total_lessons,
            self.mastery_rate * 100.0,
            self.duration
        )
    }
}

// ── CurriculumTrainer ───────────────────────────────────────────────────────

/// Trains an agent through a curriculum, tracking progress.
pub struct CurriculumTrainer {
    curriculum: Curriculum,
}

impl CurriculumTrainer {
    /// Create a new trainer for the given curriculum.
    pub fn new(curriculum: Curriculum) -> Self {
        Self { curriculum }
    }

    /// Train through the curriculum using the provided training function.
    ///
    /// The training function receives the current `Lesson` and `LessonState`,
    /// and should return the score for that attempt. A lesson is mastered
    /// when the curriculum's [`ProgressionRule`] is met within
    /// `max_attempts`; either way training then moves to the next lesson.
    pub fn train<F>(&mut self, mut train_fn: F) -> Result<CurriculumResult, CurriculumError>
    where
        F: FnMut(&Lesson, &LessonState) -> f64,
    {
        let start = Instant::now();
        let n = self.curriculum.len();
        check_count(n)?;
        let mut tracker = MasteryTracker::new(n);
        let mut lesson_states = Vec::with_capacity(n);
        for (i, lesson) in self.curriculum.lessons().iter().enumerate() {
            let rule = &self.curriculum.progression;
            lesson_states.push(run_lesson(i, lesson, rule, &mut tracker, &mut train_fn)?);
        }
        Ok(self.result(start, tracker, lesson_states))
    }

    /// Train with a schedule, generating one lesson per step.
    ///
    /// The lessons use the default threshold and attempt limit, and this
    /// curriculum's progression rule; its own lessons are not used. After
    /// each lesson an adaptive schedule is told the share of finished lessons
    /// that were mastered.
    pub fn train_with_schedule<F>(
        &mut self,
        schedule: &mut DifficultySchedule,
        mut train_fn: F,
    ) -> Result<CurriculumResult, CurriculumError>
    where
        F: FnMut(&Lesson, &LessonState) -> f64,
    {
        let start = Instant::now();
        schedule.validate()?;
        let n = schedule.steps();
        check_count(n)?;
        let mut tracker = MasteryTracker::new(n);
        let mut lesson_states = Vec::with_capacity(n);
        for i in 0..n {
            let lesson = Lesson::new(i, schedule.difficulty_at(i));
            let rule = &self.curriculum.progression;
            lesson_states.push(run_lesson(i, &lesson, rule, &mut tracker, &mut train_fn)?);
            schedule.update_mastery(tracker.mastered_count() as f64 / (i + 1) as f64)?;
        }
        Ok(self.result(start, tracker, lesson_states))
    }

    fn result(
        &self,
        start: Instant,
        tracker: MasteryTracker,
        lesson_states: Vec<LessonState>,
    ) -> CurriculumResult {
        CurriculumResult {
            curriculum_name: self.curriculum.name.clone(),
            lessons_completed: lesson_states.len(),
            total_lessons: lesson_states.len(),
            mastery_rate: tracker.mastery_rate(),
            duration: start.elapsed(),
            lesson_states,
            mastery: tracker,
        }
    }

    /// Get a reference to the curriculum.
    pub fn curriculum(&self) -> &Curriculum {
        &self.curriculum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── DifficultySchedule tests ──

    #[test]
    fn test_linear_schedule_start() {
        let s = DifficultySchedule::linear(0.1, 1.0, 10);
        assert!((s.difficulty_at(0) - 0.1).abs() < 1e-9);
    }

    #[test]
    fn test_linear_schedule_end() {
        let s = DifficultySchedule::linear(0.1, 1.0, 10);
        assert!((s.difficulty_at(10) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn test_linear_schedule_midpoint() {
        let s = DifficultySchedule::linear(0.0, 1.0, 10);
        assert!((s.difficulty_at(5) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn test_exponential_schedule_start() {
        let s = DifficultySchedule::exponential(1.0, 100.0, 4);
        assert!((s.difficulty_at(0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn test_exponential_schedule_growth() {
        let s = DifficultySchedule::exponential(1.0, 100.0, 4);
        let d2 = s.difficulty_at(2);
        assert!(d2 > 1.0 && d2 < 100.0);
    }

    #[test]
    fn test_adaptive_schedule_updates() {
        let mut s = DifficultySchedule::adaptive(0.1, 1.0, 10);
        let initial = s.difficulty_at(0);
        s.update_mastery(0.9).unwrap(); // high mastery → accelerate
                                        // Current should have moved
        assert!(s.difficulty_at(0) >= initial);
    }

    #[test]
    fn test_schedule_steps() {
        let s = DifficultySchedule::linear(0.0, 1.0, 42);
        assert_eq!(s.steps(), 42);
    }

    #[test]
    fn test_schedule_default() {
        let s = DifficultySchedule::default();
        assert_eq!(s.steps(), 10);
    }

    // ── Lesson tests ──

    #[test]
    fn test_lesson_creation() {
        let l = Lesson::new(3, 0.5);
        assert_eq!(l.index, 3);
        assert!((l.difficulty - 0.5).abs() < 1e-9);
    }

    #[test]
    fn test_lesson_pass() {
        let l = Lesson::new(0, 0.5).with_success_threshold(0.7);
        assert!(l.is_passed(0.8));
        assert!(!l.is_passed(0.6));
    }

    #[test]
    fn test_lesson_env_config() {
        let l = Lesson::new(0, 0.5)
            .with_env_config("noise", "0.1")
            .with_env_config("horizon", "10");
        assert_eq!(l.env("noise"), Some("0.1"));
        assert_eq!(l.env("horizon"), Some("10"));
        assert_eq!(l.env("missing"), None);
    }

    // ── Curriculum tests ──

    #[test]
    fn test_curriculum_from_schedule() {
        let schedule = DifficultySchedule::linear(0.1, 1.0, 5);
        let c = Curriculum::from_schedule("test", &schedule).unwrap();
        assert_eq!(c.len(), 5);
    }

    #[test]
    fn test_curriculum_empty() {
        let c = Curriculum::new("empty");
        assert!(c.is_empty());
        assert_eq!(c.len(), 0);
    }

    // ── MasteryTracker tests ──

    #[test]
    fn test_tracker_initial_state() {
        let t = MasteryTracker::new(3);
        assert_eq!(t.mastered_count(), 0);
        assert!((t.mastery_rate()).abs() < 1e-9);
    }

    #[test]
    fn test_tracker_record_mastered() {
        let mut t = MasteryTracker::new(1);
        let lesson = Lesson::new(0, 0.5).with_success_threshold(0.6);
        let mastered = t.record_attempt(0, 0.8, &lesson).unwrap();
        assert!(mastered);
        assert!(t.status(0).unwrap().is_mastered());
    }

    #[test]
    fn test_tracker_record_failed() {
        let mut t = MasteryTracker::new(1);
        let lesson = Lesson::new(0, 0.5)
            .with_success_threshold(0.9)
            .with_max_attempts(2);
        t.record_attempt(0, 0.3, &lesson).unwrap();
        let mastered = t.record_attempt(0, 0.4, &lesson).unwrap();
        assert!(!mastered);
        assert!(t.status(0).unwrap().is_failed());
    }

    #[test]
    fn test_tracker_mastery_rate() {
        let mut t = MasteryTracker::new(2);
        let lesson = Lesson::new(0, 0.5).with_success_threshold(0.5);
        t.record_attempt(0, 0.8, &lesson).unwrap();
        assert!((t.mastery_rate() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn test_tracker_lessons_for_review() {
        let mut t = MasteryTracker::new(2);
        let lesson = Lesson::new(0, 0.5)
            .with_success_threshold(0.6)
            .with_max_attempts(2);
        // Lesson 0: mastered with score just above threshold
        t.record_attempt(0, 0.65, &lesson).unwrap();
        // Lesson 1: failed
        t.record_attempt(1, 0.3, &lesson).unwrap();
        t.record_attempt(1, 0.4, &lesson).unwrap();

        let review = t.lessons_for_review(0.6);
        assert!(review.contains(&0)); // low mastery score
        assert!(review.contains(&1)); // failed
    }

    // ── LessonState tests ──

    #[test]
    fn test_lesson_state_best_score() {
        let mut s = LessonState::new();
        s.record(0.3);
        s.record(0.7);
        s.record(0.5);
        assert!((s.best_score() - 0.7).abs() < 1e-9);
    }

    #[test]
    fn test_lesson_state_average() {
        let mut s = LessonState::new();
        s.record(0.4);
        s.record(0.6);
        assert!((s.average_score() - 0.5).abs() < 1e-9);
    }

    #[test]
    fn test_consecutive_passes() {
        let mut s = LessonState::new();
        s.record(0.3);
        s.record(0.8);
        s.record(0.9);
        s.record(0.85);
        assert_eq!(s.consecutive_passes(0.7), 3);
    }

    // ── CurriculumTrainer tests ──

    #[test]
    fn test_trainer_perfect_score() {
        let schedule = DifficultySchedule::linear(0.1, 1.0, 5);
        let curriculum = Curriculum::from_schedule("perfect", &schedule).unwrap();
        let mut trainer = CurriculumTrainer::new(curriculum);
        let result = trainer.train(|_lesson, _state| 1.0).unwrap();
        assert!(result.fully_mastered());
        assert_eq!(result.lessons_completed(), 5);
    }

    #[test]
    fn test_trainer_all_fail() {
        let schedule = DifficultySchedule::linear(0.1, 1.0, 3);
        let curriculum = Curriculum::from_schedule("fail", &schedule).unwrap();
        let mut trainer = CurriculumTrainer::new(curriculum);
        let result = trainer.train(|_lesson, _state| 0.1).unwrap();
        assert!(!result.fully_mastered());
        assert_eq!(result.lessons_completed(), 3);
    }

    #[test]
    fn test_curriculum_result_summary() {
        let result = CurriculumResult {
            curriculum_name: "test".to_string(),
            lessons_completed: 4,
            total_lessons: 5,
            mastery_rate: 0.8,
            duration: Duration::from_secs(10),
            lesson_states: vec![],
            mastery: MasteryTracker::new(0),
        };
        let summary = result.summary();
        assert!(summary.contains("test"));
        assert!(summary.contains("4/5"));
        assert!(summary.contains("80.0%"));
    }
}

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
