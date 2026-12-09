; The installer already runs elevated (perMachine), so this is the only UAC prompt WinWatch ever needs (PLAN Phase 8/9).
; The collector starts at every sign-in with admin rights (needed for USN, ETW and other users' BITS jobs).
; It lives in Program Files, which only admins can change, so the elevated task can't be hijacked by a user-level program.
!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog 'schtasks /Create /F /TN "WinWatch Collector" /SC ONLOGON /RL HIGHEST /TR "\"$INSTDIR\winwatch-collector.exe\" --background"'
  nsExec::ExecToLog 'schtasks /Run /TN "WinWatch Collector"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  nsExec::ExecToLog 'schtasks /End /TN "WinWatch Collector"'
  nsExec::ExecToLog 'schtasks /Delete /F /TN "WinWatch Collector"'
!macroend
