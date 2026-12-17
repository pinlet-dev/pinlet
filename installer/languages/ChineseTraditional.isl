; *** Inno Setup 6 Traditional Chinese messages for Pinlet ***

[LangOptions]
LanguageName=<7E41><9AD4><4E2D><6587>
LanguageID=$0404
LanguageCodePage=950
DialogFontName=Microsoft JhengHei UI
DialogFontSize=9
WelcomeFontName=Microsoft JhengHei UI
WelcomeFontSize=12

[Messages]

; *** Application titles
SetupAppTitle=安裝
SetupWindowTitle=安裝 - %1
UninstallAppTitle=解除安裝
UninstallAppFullTitle=解除安裝 %1

; *** Misc. common
InformationTitle=資訊
ConfirmTitle=確認
ErrorTitle=錯誤

; *** SetupLdr messages
SetupLdrStartupMessage=即將安裝 %1，是否要繼續？
LdrCannotCreateTemp=無法建立暫存檔案，安裝已中止
LdrCannotExecTemp=無法在暫存資料夾中執行檔案，安裝已中止
HelpTextNote=

; *** Startup error messages
LastErrorMessage=%1。%n%n錯誤 %2：%3
SetupFileMissing=安裝資料夾中缺少檔案 %1。請修正該問題或重新取得安裝程式。
SetupFileCorrupt=安裝檔案已損毀，請重新取得安裝程式。
SetupFileCorruptOrWrongVer=安裝檔案已損毀或與此版本的安裝程式不相容，請重新取得安裝程式。
InvalidParameter=命令列包含無效參數：%n%n%1
SetupAlreadyRunning=安裝程式已在執行中。
WindowsVersionNotSupported=此程式不支援您目前使用的 Windows 版本。
WindowsServicePackRequired=此程式需要 %1 Service Pack %2 或更新版本。
NotOnThisPlatform=此程式無法在 %1 上執行。
OnlyOnThisPlatform=此程式必須在 %1 上執行。
OnlyOnTheseArchitectures=此程式僅能安裝於支援以下處理器架構的 Windows 系統：%n%n%1
WinVersionTooLowError=此程式需要 %1 %2 或更新版本。
WinVersionTooHighError=此程式無法安裝於 %1 %2 或更新版本。
AdminPrivilegesRequired=安裝此程式需要系統管理員權限。
PowerUserPrivilegesRequired=安裝此程式需要系統管理員或 Power Users 群組成員權限。
SetupAppRunningError=安裝程式偵測到 %1 目前正在執行中。%n%n請先關閉所有正在執行的執行個體，然後按一下「確定」繼續，或按一下「取消」結束。
UninstallAppRunningError=解除安裝程式偵測到 %1 目前正在執行中。%n%n請先關閉所有正在執行的執行個體，然後按一下「確定」繼續，或按一下「取消」結束。

; *** Misc. errors
ErrorCreatingDir=安裝程式無法建立資料夾「%1」
ErrorTooManyFilesInDir=無法在資料夾「%1」中建立檔案，因為該資料夾包含過多檔案

; *** Setup common messages
ExitSetupTitle=結束安裝
ExitSetupMessage=安裝尚未完成。如果現在結束，將不會安裝此程式。%n%n您可以稍後再次執行安裝程式以完成安裝。%n%n確定要結束安裝嗎？
AboutSetupMenuItem=關於安裝程式(&A)...
AboutSetupTitle=關於安裝程式
AboutSetupMessage=%1 版本 %2%n%3%n%n%1 首頁：%n%4
AboutSetupNote=
TranslatorNote=

; *** Buttons
ButtonBack=< 上一步(&B)
ButtonNext=下一步(&N) >
ButtonInstall=安裝(&I)
ButtonOK=確定
ButtonCancel=取消
ButtonYes=是(&Y)
ButtonYesToAll=全部皆是(&A)
ButtonNo=否(&N)
ButtonNoToAll=全部皆否(&O)
ButtonFinish=完成(&F)
ButtonBrowse=瀏覽(&B)...
ButtonWizardBrowse=瀏覽(&R)...
ButtonNewFolder=新增資料夾(&M)

; *** "Select Language" dialog messages
SelectLanguageTitle=選擇安裝語言
SelectLanguageLabel=請選擇安裝過程中使用的語言。

; *** Common wizard text
ClickNext=按一下「下一步」繼續，或按一下「取消」結束安裝程式。
BeveledLabel=
BrowseDialogTitle=瀏覽資料夾
BrowseDialogLabel=請在下方清單中選擇一個資料夾，然後按一下「確定」。
NewFolderName=新增資料夾

; *** "Welcome" wizard page
WelcomeLabel1=歡迎使用 [name] 安裝精靈
WelcomeLabel2=即將在您的電腦上安裝 [name/ver]。%n%n建議您在繼續之前先關閉所有其他應用程式。

; *** "Select Destination Location" wizard page
WizardSelectDir=選擇目標位置
SelectDirDesc=您想將 [name] 安裝到哪裡？
SelectDirLabel3=安裝程式將把 [name] 安裝到以下資料夾。
SelectDirBrowseLabel=按一下「下一步」繼續。如果您想選擇其他資料夾，請按一下「瀏覽」。
DiskSpaceGBLabel=至少需要 [gb] GB 的可用磁碟空間。
DiskSpaceMBLabel=至少需要 [mb] MB 的可用磁碟空間。
CannotInstallToNetworkDrive=安裝程式無法安裝到網路磁碟機。
CannotInstallToUNCPath=安裝程式無法安裝到 UNC 路徑。
InvalidPath=請輸入包含磁碟機代號的完整路徑，例如：%n%nC:\APP%n%n或以下格式的 UNC 路徑：%n%n\\server\share
InvalidDrive=所選磁碟機或 UNC 共用不存在或無法存取，請選擇其他位置。
DiskSpaceWarningTitle=磁碟空間不足
DiskSpaceWarning=安裝程式至少需要 %1 KB 可用空間，但所選磁碟機僅剩 %2 KB 可用。%n%n是否仍要繼續？
DirNameTooLong=資料夾名稱或路徑過長。
InvalidDirName=資料夾名稱無效。
BadDirName32=資料夾名稱不能包含以下任一字元：%n%n%1
DirExistsTitle=資料夾已存在
DirExists=資料夾：%n%n%1%n%n已經存在。是否仍要安裝到此資料夾？
DirDoesntExistTitle=資料夾不存在
DirDoesntExist=資料夾：%n%n%1%n%n不存在。是否要建立該資料夾？

; *** "Select Additional Tasks" wizard page
WizardSelectTasks=選擇附加工作
SelectTasksDesc=您想要執行哪些附加工作？
SelectTasksLabel2=請選擇在安裝 [name] 時需要執行的附加工作，然後按一下「下一步」。

; *** "Select Start Menu Folder" wizard page
WizardSelectProgramGroup=選擇開始功能表資料夾
SelectStartMenuFolderDesc=您想把程式的捷徑放在哪裡？
SelectStartMenuFolderLabel3=安裝程式將在以下開始功能表資料夾中建立程式的捷徑。
SelectStartMenuFolderBrowseLabel=按一下「下一步」繼續。如果您想選擇其他資料夾，請按一下「瀏覽」。
MustEnterGroupName=請輸入一個資料夾名稱。
GroupNameTooLong=資料夾名稱或路徑過長。
InvalidGroupName=資料夾名稱無效。
BadGroupName=資料夾名稱不能包含以下任一字元：%n%n%1
NoProgramGroupCheck2=不要建立開始功能表資料夾(&D)

; *** "Ready to Install" wizard page
WizardReady=準備安裝
ReadyLabel1=安裝程式現已準備好開始在您的電腦上安裝 [name]。
ReadyLabel2a=按一下「安裝」繼續，或按一下「上一步」檢查或變更任何設定。
ReadyLabel2b=按一下「安裝」繼續安裝。
ReadyMemoDir=目標位置：
ReadyMemoType=安裝類型：
ReadyMemoComponents=已選取元件：
ReadyMemoGroup=開始功能表資料夾：
ReadyMemoTasks=附加工作：

; *** "Preparing to Install" wizard page
WizardPreparing=正在準備安裝
PreparingDesc=安裝程式正在準備將 [name] 安裝到您的電腦上。
PreviousInstallNotCompleted=先前的安裝或解除安裝尚未完成，必須重新啟動電腦才能完成該作業。%n%n重新啟動電腦後，請再次執行安裝程式以安裝 [name]。
CannotContinue=安裝程式無法繼續，請按一下「取消」結束。
ApplicationsFound=以下應用程式正在使用安裝程式需要更新的檔案。建議允許安裝程式自動關閉這些應用程式。
ApplicationsFound2=以下應用程式正在使用安裝程式需要更新的檔案。建議允許安裝程式自動關閉這些應用程式，安裝完成後安裝程式將嘗試重新啟動它們。
CloseApplications=自動關閉應用程式(&A)
DontCloseApplications=不要關閉應用程式(&D)
ErrorCloseApplications=安裝程式無法自動關閉所有應用程式。建議您先手動關閉所有使用相關檔案的應用程式再繼續。
PrepareToInstallNeedsRestart=安裝程式必須重新啟動您的電腦。重新啟動後，請再次執行安裝程式以完成 [name] 的安裝。%n%n是否立即重新啟動？

; *** "Installing" wizard page
WizardInstalling=正在安裝
InstallingLabel=正在將 [name] 安裝到您的電腦上，請稍候。

; *** "Setup Completed" wizard page
FinishedHeadingLabel=[name] 安裝完成
FinishedLabelNoIcons=安裝程式已完成在您的電腦上安裝 [name]。
FinishedLabel=安裝程式已完成在您的電腦上安裝 [name]。您可以透過已建立的捷徑啟動此應用程式。
ClickFinish=按一下「完成」結束安裝程式。
FinishedRestartLabel=必須重新啟動電腦才能完成 [name] 的安裝。是否立即重新啟動？
FinishedRestartMessage=必須重新啟動電腦才能完成 [name] 的安裝。%n%n是否立即重新啟動？
YesRadio=是，立即重新啟動電腦(&Y)
NoRadio=否，稍後手動重新啟動電腦(&N)
RunEntryExec=執行 %1
RunEntryShellExec=檢視 %1

; *** Installation phase messages
SetupAborted=安裝未完成。%n%n請修正問題後重新執行安裝程式。
AbortRetryIgnoreSelectAction=選擇動作
AbortRetryIgnoreRetry=重試(&T)
AbortRetryIgnoreIgnore=略過錯誤並繼續(&I)
AbortRetryIgnoreCancel=取消安裝
RetryCancelSelectAction=選擇動作
RetryCancelRetry=重試(&T)
RetryCancelCancel=取消

; *** Installation status messages
StatusClosingApplications=正在關閉應用程式...
StatusCreateDirs=正在建立資料夾...
StatusExtractFiles=正在解壓縮檔案...
StatusDownloadFiles=正在下載檔案...
StatusCreateIcons=正在建立捷徑...
StatusCreateIniEntries=正在建立 INI 項目...
StatusCreateRegistryEntries=正在建立登錄項目...
StatusRegisterFiles=正在註冊檔案...
StatusSavingUninstall=正在儲存解除安裝資訊...
StatusRunProgram=正在完成安裝...
StatusRestartingApplications=正在重新啟動應用程式...
StatusRollback=正在復原變更...

; *** Uninstaller messages
UninstallNotFound=檔案「%1」不存在，無法解除安裝。
UninstallOpenError=無法開啟檔案「%1」，無法解除安裝
UninstallUnsupportedVer=此版本的解除安裝程式無法辨識解除安裝記錄檔「%1」的格式，無法解除安裝
UninstallUnknownEntry=解除安裝記錄中遇到未知項目 (%1)
ConfirmUninstall=確定要徹底移除 %1 及其所有元件嗎？
UninstallOnlyOnWin64=此安裝僅能在 64 位元 Windows 上解除安裝。
OnlyAdminCanUninstall=此安裝僅能由具備系統管理員權限的使用者解除安裝。
UninstallStatusLabel=正在從您的電腦中移除 %1，請稍候。
UninstalledAll=已成功從您的電腦中移除 %1。
UninstalledMost=%1 解除安裝完成。%n%n部分項目無法自動移除，您可以手動刪除它們。
UninstalledAndNeedsRestart=必須重新啟動電腦才能完成 %1 的解除安裝。%n%n是否立即重新啟動？
UninstallDataCorrupted=檔案「%1」已損毀，無法解除安裝

; *** Uninstallation phase messages
WizardUninstalling=正在解除安裝
StatusUninstalling=正在解除安裝 %1...

; *** Shutdown block reasons
ShutdownBlockReasonInstallingApp=正在安裝 %1。
ShutdownBlockReasonUninstallingApp=正在解除安裝 %1。

[CustomMessages]
NameAndVersion=%1 版本 %2
AdditionalIcons=附加捷徑：
CreateDesktopIcon=建立桌面捷徑(&D)
CreateQuickLaunchIcon=建立快速啟動列捷徑(&Q)
ProgramOnTheWeb=%1 官方網站
UninstallProgram=解除安裝 %1
LaunchProgram=啟動 %1
AutoStartProgramGroupDescription=啟動：
AutoStartProgram=開機自動啟動 %1
