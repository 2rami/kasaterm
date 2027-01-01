//! Direct-PTY backend for kasaterm. Spawns a shell into a real PTY via
//! `portable-pty` (so the same code path lights up macOS/Linux's
//! BSD-style PTY and Windows' ConPTY), feeds the byte stream through
//! `alacritty_terminal`'s VT processor, and emits the same
//! `ScreenUpdate` shape tmux-bridge produces so the renderer doesn't
//! care which backend is driving it.
//!
//! Phase C scope. Single-PTY MVP — multi-pane multiplexing is the
//! follow-up. The cmux-style socket API can already split panes when
//! the tmux backend is running; once Phase C is past MVP we add an
//! in-process multiplexer (`Workspace` of `PtySession`s).

pub mod block_lines;
#[cfg(windows)]
mod conpty;
pub mod events;
pub mod input_trace;
pub mod layout;
mod host;
mod kitty;
mod procinfo;
mod state;

pub use crossbeam_channel::Receiver as ScreenReceiver;
pub use std::sync::mpsc::Receiver as TapReceiver;
pub use host::{set_clipboard_read_policy, set_host_policy, ClipboardRead, ClipboardSink, HostPolicy};
pub use kitty::{cell_pixels, set_cell_pixels};
pub use layout::{bento, bento_shape, fleet, fleet_capacity, Bento, Divider, DockSpot, PtyLayout, SplitDir};
pub use procinfo::{
    bundled_conpty_loaded, pid_alive, proc_brief, process_argv, process_cmdline, process_env_var, process_env_vars,
    runs_on_tty, terminate_pid, wait_exit, ProcBrief,
};
#[cfg(windows)]
pub use procinfo::open_files;
pub use state::{
    agent_for_shell, agent_nested_in_pane, agent_pid_for_pane, agent_pid_for_pane_shared, agent_pid_for_shell, agent_pid_for_shell_shared, input_shell_pid, keep_session, kept_sessions, live_sessions, lookup_session,
    release_session, ExtEvent, ExternalIo, HeldProcess,
    process_table, process_table_shared, fresh_process_table, known_program, program_kind,
    register_session, set_host_colors, AgentKind, AgentSpec, BlockedKind, CommandBlock, ProgramReport, ProgramState, PromptAnchor, PtyOptions,
    AGENT_TABLE, FIND_MAX, FindHit,
    PtySession, ShellCandidate, ShellCompletion, split_shell, ResumeRecord, RESUME_TOKEN_ENV, ViewerRevision, ViewerSnapshot,
};
#[cfg(unix)]
pub use state::Adoption;
