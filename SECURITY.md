# Security policy

alkaline can run as Administrator and can change Windows settings, so security reports are taken seriously.

## Supported versions

Only the [latest release](https://github.com/Hansolox80/alkaline/releases/latest) receives fixes.

## Reporting a vulnerability

**Please don't open a public issue.** Use
[private vulnerability reporting](https://github.com/Hansolox80/alkaline/security/advisories/new) on GitHub.

Include the version of alkaline and of Windows, the steps to reproduce the problem and what an attacker would gain.

This project is maintained by one person in their free time. You can expect an answer, but not a guaranteed deadline.

## Areas of particular interest

- Anything that lets another program or user gain Administrator rights through alkaline
- Loading of libraries or executables from places other people can write to
- The dashboard on the phone and the local AI shared on the network: access without the code, access from outside the local network, or any
  way to change the PC
- The components and drivers that alkaline installs: a file that runs without being checked, or changed between the check and the run
- What a model file can do to the app when it is inspected or opened
- Changes to Windows that can't be undone by **Restore**
