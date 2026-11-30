$ws = New-Object -ComObject WScript.Shell
$desktop = [Environment]::GetFolderPath('Desktop')
$lnk = $ws.CreateShortcut("$desktop\Video Downloader.lnk")
$lnk.TargetPath = 'C:\Users\user\VideoDownloader\legacy\VideoDownloader.bat'
$lnk.WorkingDirectory = 'C:\Users\user\VideoDownloader'
$lnk.Description = 'Video Downloader locale (yt-dlp + gallery-dl)'
$lnk.Save()
Write-Output "OK: $desktop\Video Downloader.lnk"
