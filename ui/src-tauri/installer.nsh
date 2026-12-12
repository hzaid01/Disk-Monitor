; The installer already runs elevated (perMachine), so this is the only UAC prompt WinWatch ever needs (PLAN Phase 8/9).
; The collector starts at every sign-in with admin rights (needed for USN, ETW and other users' BITS jobs).
; It lives in Program Files, which only admins can change, so the elevated task can't be hijacked by a user-level program.
; In NSIS strings `$$` is a literal `$` (PowerShell variables); `$INSTDIR` is NSIS's install folder.

; Stops the running collector (supervisor + worker) and its ETW session, so files can be replaced or removed
; and no "WinWatch-Net" kernel trace session is left running until reboot.
!macro WINWATCH_STOP_COLLECTOR
  nsExec::ExecToLog 'schtasks /End /TN "WinWatch Collector"'
  nsExec::ExecToLog 'taskkill /F /T /IM winwatch-collector.exe'
  nsExec::ExecToLog 'logman stop "WinWatch-Net" -ets'
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro WINWATCH_STOP_COLLECTOR
!macroend

; schtasks /Create can't set these, and its defaults stop the collector on battery power and after 72 hours.
!macro NSIS_HOOK_POSTINSTALL
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$ErrorActionPreference = $\'Stop$\'; $$a = New-ScheduledTaskAction -Execute $\'$INSTDIR\winwatch-collector.exe$\' -Argument $\'--background$\'; $$t = New-ScheduledTaskTrigger -AtLogOn; $$s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 1) -MultipleInstances IgnoreNew; $$p = New-ScheduledTaskPrincipal -UserId ([Security.Principal.WindowsIdentity]::GetCurrent().Name) -LogonType Interactive -RunLevel Highest; Register-ScheduledTask -TaskName $\'WinWatch Collector$\' -Action $$a -Trigger $$t -Settings $$s -Principal $$p -Force | Out-Null"'
  nsExec::ExecToLog 'schtasks /Run /TN "WinWatch Collector"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro WINWATCH_STOP_COLLECTOR
  nsExec::ExecToLog 'schtasks /Delete /F /TN "WinWatch Collector"'
!macroend
