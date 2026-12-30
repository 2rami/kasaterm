# Long jobs

Read this only when you start a long build, test or server. Run short lookups and checks in the current tool and skip this procedure. Keep read-only watching of status or completion as a background watch too, without a new shell pane.

Before and during the run, check CPU, memory pressure, swap, disk and your own leftover jobs on **the machine where the job really runs**. If the load is high, reduce the number of concurrent runs together with whoever owns that work, and do not overlap heavy builds, simulators and browser tests on one machine. Go by how much room the machine has and how heavy the work is, not by a fixed number of characters.

1. Choose a new log folder for each run and fix the exact command and working directory. Inside KasaTerm, run it in a new shell pane for the job; outside, use the background job tool you have.
2. Keep stdout and stderr in the log and record the real exit code. With a pipe, use `pipefail` or keep the original command's exit code. Do not let an `echo` after a failure stand in for success.
3. Address the new KasaTerm shell by the ID in the `split` response. Run the script you prepared and end the shell when it finishes. Do not send shell commands to a running character's input box.
4. Set up a separate watch that ends on success or failure. For a KasaTerm pane, do not repeat `peek`: start it with `launch <pane> --wait [--for 30m] [--json] -- '<command>'`, or wait for a command already running with `wait <pane> [--for 30m]`. Exit codes are 0 success, 1 failure, 3 timeout and 4 pane gone; the command's own exit code is `exit_code` in `--json` (`exit_known:false` means there is no shell integration to tell). For a server, wait until it is up with `wait <pane> --text '<regex of the ready message>'`; while a command runs, it looks only at that command's output. To watch several panes together, keep `events [--pane <pane>] --json` as a background watch. Read only changes such as progress, errors and disconnects, and the log tail you need. Do not keep printing the same full log or status.
5. Check the exit code and the output files before you report. For a server, record the port, the response and how to stop it. After a failure, find the cause before retrying, and do not repeat the same failure forever.
6. Clean up only the PIDs, panes and temporary files recorded in this run. Once you have reviewed the result, also close your own test browsers, simulators and servers. For a job that must stay, leave its owner, purpose and end time. Do not kill processes by name or delete files in the shared `/tmp`. Keep as much evidence as needed.

Deployment follows the approved scope of the work and that product's own procedure. This guide does not grant permission for new outside work.
