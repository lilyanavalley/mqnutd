
use std::path::PathBuf;
use serde::{Deserialize, Serialize};
use crate::{ DIRECTORIES_QUALIFIER, DIRECTORIES_ORGANIZATION, DIRECTORIES_APPLICATION };


/// Daemon operating mode.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Read NUT status and publish it to MQTT.
    Publisher,
    /// Subscribe to MQTT status and execute a plan when triggered.
    Subscriber,
}

/// NUT server connection settings (required for `publisher` mode).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NutConfig {
    /// Hostname or IP address of the NUT server (`upsd`).
    pub host: String,
    /// TCP port of the NUT server (default: 3493).
    #[serde(default = "default_nut_port")]
    pub port: u16,
    /// UPS device name as configured in `ups.conf`.
    pub ups_name: String,
    /// Optional NUT username.
    pub username: Option<String>,
    /// Optional NUT password.
    pub password: Option<String>,
}

fn default_nut_port() -> u16 {
    3493
}

/// MQTT broker connection settings.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct MqttConfig {
    /// Hostname or IP address of the MQTT broker.
    pub host: String,
    /// MQTT broker port (default: 1883).
    #[serde(default = "default_mqtt_port")]
    pub port: u16,
    /// MQTT client identifier (must be unique per broker).
    pub client_id: String,
    /// Optional MQTT username.
    pub username: Option<String>,
    /// Optional MQTT password.
    pub password: Option<String>,
    /// MQTT keep-alive interval in seconds (default: 30).
    #[serde(default = "default_keepalive")]
    pub keepalive_secs: u64,
}

fn default_mqtt_port() -> u16 {
    1883
}

fn default_keepalive() -> u64 {
    30
}

/// MQTT topic configuration.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TopicsConfig {
    /// Topic where the publisher writes — and the subscriber reads — the UPS status string
    /// (e.g. `"OL"`, `"OB"`, `"LB OB"`).
    pub status: String,
    /// Topic for the battery charge percentage (e.g. `"75.5"`).
    pub charge: String,
    /// Last Will Testament topic.  The broker publishes `"offline"` here when the publisher
    /// disconnects unexpectedly; subscribers treat this as an emergency trigger.
    pub lwt: String,
}

/// Plan that drives the shutdown decision.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PlanConfig {
    /// Shut down when battery charge (%) drops **below** this value while on battery.
    #[serde(default = "default_charge_threshold")]
    pub charge_threshold: f32,
    /// Shut down immediately when the UPS status contains any of these tokens
    /// (e.g. `["LB"]` for low-battery).
    #[serde(default = "default_trigger_statuses")]
    pub trigger_statuses: Vec<String>,
    /// Prevent mqnutd-initiated shutdown when a plan is in effect and this many shutdowns were previously initiated before.
    // * This only takes effect if:
    // *   - this machine restarted in conditions that trigger this plan again,
    // *   - the value of this 'backoff' count is exceeded.
    #[serde(default = "default_backoff_counter")]
    pub backoff_counter: usize,
    /// Prevent mqnutd-initiated shutdown when a plan is in effect and this much time hasn't elapsed yet since self run time.
    // * This only takes effect if:
    // *   - this machine restarted in conditions that trigger this plan again,
    // *   - the value of this 'backoff' time is NOT exceeded.
    #[serde(default = "default_backoff_delay")]
    pub backoff_delay: usize
}

// TODO: Consider rewriting the following defaults into one Default trait.

fn default_charge_threshold() -> f32 {
    20.0
}

fn default_trigger_statuses() -> Vec<String> {
    vec!["LB".to_string()]
}

fn default_backoff_counter() -> usize {
    1 // 1 shutdown
}

fn default_backoff_delay() -> usize {
    180 // 3 minutes
}

/// How to perform the shutdown action.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum ExecutorConfig {
    /// Invoke `systemctl poweroff` via systemd (default).
    Systemd,
    /// Run an arbitrary shell command.
    Command {
        /// Full shell command to execute (passed to `sh -c`).
        command: String,
    },
}

impl Default for ExecutorConfig {
    fn default() -> Self {
        ExecutorConfig::Systemd
    }
}

/// Runtime daemon settings.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DaemonConfig {
    /// How often to poll NUT (publisher) or evaluate state (subscriber), in seconds.
    #[serde(default = "default_poll_interval")]
    pub poll_interval_secs: u64,
    /// Subscriber: trigger the plan if the MQTT broker cannot be reached for this many seconds.
    /// Set to `0` to disable.
    #[serde(default = "default_reconnect_timeout")]
    pub mqtt_reconnect_timeout_secs: u64,
}

fn default_poll_interval() -> u64 {
    10
}

fn default_reconnect_timeout() -> u64 {
    60
}

/// Top-level daemon configuration (loaded from a TOML file).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Config {
    /// Operating mode of this daemon instance.
    pub mode: Mode,
    /// NUT server settings — required when `mode = "publisher"`.
    pub nut: Option<NutConfig>,
    pub mqtt: MqttConfig,
    pub topics: TopicsConfig,
    pub plan: PlanConfig,
    #[serde(default)]
    pub executor: ExecutorConfig,
    #[serde(default = "default_daemon")]
    pub daemon: DaemonConfig,
}

impl Config {

    pub const POSSIBLE_CONFIG_PATHS: [&str; 2] = [
        "config.toml", // same directory as the executable, likely for testing purposes.
        "/etc/mqnutd/config.toml"
    ];

    /// Traverse some of the locations that a config could exist...
    /// 
    /// This method decides *one* path, and only the most-preferred one. This could be in `/etc`, it could also be in
    /// the user's local home directory... The precedence is that the following right-hand side overrides the 
    /// left-hand side: `system-level` -> `user-level`. Additionally, this method checks for a config file next to 
    /// the executable, which is the same priority as `system-level`.
    pub fn config_path_traversal() -> Option<PathBuf> {

        let mut decided_path: Option<PathBuf> = Option::None;

        // * If a system-level config file exists, use that.
        for possible_paths in Self::POSSIBLE_CONFIG_PATHS {
            if std::fs::exists(possible_paths).is_ok_and(|exists| exists == true) {
                decided_path = Some(PathBuf::from(possible_paths))
            }
        }

        // * If there are existing config files for the local user...
        if let Some(directories) = directories::ProjectDirs::from(
            DIRECTORIES_QUALIFIER, DIRECTORIES_ORGANIZATION, DIRECTORIES_APPLICATION
        ) {
            let mut user_path = directories.config_local_dir().to_path_buf();
            user_path.push(Self::POSSIBLE_CONFIG_PATHS[0]);
            // * Check the file exists
            if std::fs::exists(user_path.as_path()).is_ok_and(|exists| exists == true) {
                decided_path = Some(user_path.to_path_buf()); // * Use them.
            }
        }

        decided_path

    }

}

// I didn't add this to the impl of Config because I don't know if `#[serde(default = "default_daemon")]` can read
// methods like that.
// TODO: ^^^^^^^ can I?
fn default_daemon() -> DaemonConfig {
    DaemonConfig {
        poll_interval_secs: default_poll_interval(),
        mqtt_reconnect_timeout_secs: default_reconnect_timeout(),
    }
}
