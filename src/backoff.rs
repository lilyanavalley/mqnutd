
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tracing::{debug, info};

use crate::{
    { DIRECTORIES_QUALIFIER, DIRECTORIES_ORGANIZATION, DIRECTORIES_APPLICATION }, 
    config::PlanConfig,
    error::Result
};


/// Stateful disk record of the machine's execution of a plan for backoff.
#[derive(Debug, Serialize, Deserialize)]
pub struct BackoffDatabase {
    /// The backoff counter value this database was created with.
    /// Used to detect config changes between power cycles.
    backoff_executed_on_counter: usize,

    /// The backoff delay value this database was created with.
    /// Used to detect config changes between power cycles.
    backoff_executed_on_delay: usize,

    /// How many shutdown cycles has mqnutd specifically called for?
    /// This only counts assisted shutdowns in the same period of triggered plans.
    /// When the machine powers back on in triggering conditions, we compare this to the plan.
    /// If we exceed the allowed cycles, we back off.
    power_cycle_count: usize,

    /// Whether this database recorded a state that overrides plans.
    /// If so, we hold this sentiment into the future, at least until the database is removed.
    currently_backing_off: bool,
}

impl BackoffDatabase {
    /// Create a new database in memory with the desired plan.
    ///
    /// Starts fresh state making no assumptions about previous databases.
    pub fn new(plan: &PlanConfig) -> Self {
        BackoffDatabase {
            backoff_executed_on_counter: plan.backoff_counter,
            backoff_executed_on_delay: plan.backoff_delay,
            power_cycle_count: 0,
            currently_backing_off: false,
        }
    }

    /// Get a database if one exists on disk.
    pub fn load() -> Result<Self> {
        let path = Self::database_path()?;
        let content = fs::read_to_string(&path)?;
        let db = toml::from_str::<BackoffDatabase>(&content)?;
        debug!(path = ?path, "Loaded backoff database");
        Ok(db)
    }

    /// Write the database to disk.
    pub fn save(&self) -> Result<()> {
        let path = Self::database_path()?;

        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let content = toml::to_string_pretty(self)?;
        fs::write(&path, content)?;
        debug!(path = ?path, "Saved backoff database");
        Ok(())
    }

    /// Delete the database file, if it exists.
    #[allow(dead_code)]
    pub fn delete() -> Result<()> {
        let path = Self::database_path()?;
        if path.exists() {
            fs::remove_file(&path)?;
            debug!(path = ?path, "Deleted backoff database");
        }
        Ok(())
    }

    /// Get the path of the database file.
    fn database_path() -> Result<PathBuf> {
        let proj_dirs = directories::ProjectDirs::from(
            DIRECTORIES_QUALIFIER,
            DIRECTORIES_ORGANIZATION,
            DIRECTORIES_APPLICATION,
        )
        .ok_or(crate::error::Error::NoCacheDir)?;

        Ok(proj_dirs.cache_dir().join("backoff.toml"))
    }

    /// Compares plans between the current disk record and the current config.
    ///
    /// Returns `true` if plans match; `false` if there's a mismatch (triggering backoff).
    pub fn plans_match(&self, current_plan: &PlanConfig) -> bool {
        self.backoff_executed_on_counter == current_plan.backoff_counter
            && self.backoff_executed_on_delay == current_plan.backoff_delay
    }

    /// How many power cycles have we seen so far?
    #[allow(dead_code)]
    pub fn power_cycle_count(&self) -> usize {
        self.power_cycle_count
    }

    /// Increment the power cycle count by one and persist to disk.
    pub fn increment_cycle_count(&mut self) -> Result<()> {
        self.power_cycle_count += 1;
        self.save()?;
        Ok(())
    }

    /// Set the backoff flag.
    pub fn set_backing_off(&mut self, backing_off: bool) {
        self.currently_backing_off = backing_off;
    }

    /// Is backoff currently active?
    pub fn is_backing_off(&self) -> bool {
        self.currently_backing_off
    }

    /// Determine if shutdown should be prevented based on backoff conditions.
    ///
    /// Returns `true` if we should back off (don't shutdown); `false` if we should proceed.
    /// This checks multiple conditions:
    /// 1. Plan configuration changes
    /// 2. Exceeded shutdown cycle count
    /// 3. Active backoff flag
    /// 4. Insufficient runtime for the backoff delay
    pub fn should_prevent_shutdown(
        &mut self,
        current_plan: &PlanConfig,
        runtime: Instant,
    ) -> Result<bool> {
        // Check if plans match
        if !self.plans_match(current_plan) {
            info!("Plan configuration changed since last shutdown — backing off for safety");
            self.set_backing_off(true);
            self.save()?;
            return Ok(true);
        }

        // Check if cycle count exceeded
        if self.power_cycle_count >= current_plan.backoff_counter {
            info!(
                cycles = self.power_cycle_count,
                limit = current_plan.backoff_counter,
                "Shutdown cycle limit exceeded — backing off"
            );
            return Ok(true);
        }

        // Check persistent backoff flag
        if self.is_backing_off() {
            info!("Previously recorded backoff state — continuing to back off");
            return Ok(true);
        }

        // Check if enough time has elapsed
        let elapsed_secs = runtime.elapsed().as_secs();
        if elapsed_secs < current_plan.backoff_delay as u64 {
            info!(
                elapsed = elapsed_secs,
                backoff_delay = current_plan.backoff_delay,
                "Backoff delay not yet elapsed — preventing shutdown"
            );
            return Ok(true);
        }

        // All checks passed — safe to shutdown
        // Mark that we're proceeding with shutdown for next cycle
        self.set_backing_off(true);
        self.increment_cycle_count()?;

        Ok(false)
    }
}
