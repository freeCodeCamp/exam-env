; Setup starts before the updater exits. On updates only, allow up to 20
; quarter-second waits for locks to clear before Tauri's normal check.
!macro NSIS_HOOK_PREINSTALL
  ${If} $UpdateMode = 1
    System::Store S
    StrCpy $5 20
    ${DoWhile} $5 > 0
      ; A session can keep reporting a process after it exits. Query afresh.
      !insertmacro RestartManager_StartSession $4
      ${If} $4 == ""
        ${ExitDo}
      ${EndIf}
      !insertmacro RestartManager_RegisterFile $4 "$INSTDIR\${MAINBINARYNAME}.exe"
      ${If} $0 = 0
        System::Call 'RSTRTMGR::RmGetList(i r4, *i .r1, *i 0, p 0, *i .r3) i .r0'
      ${EndIf}
      !insertmacro RestartManager_EndSession $4
      ${If} $0 != ${ERROR_MORE_DATA}
        ${ExitDo}
      ${EndIf}
      Sleep 250
      IntOp $5 $5 - 1
    ${Loop}
    System::Store L
  ${EndIf}
!macroend
