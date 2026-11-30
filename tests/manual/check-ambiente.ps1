# Verifica cosa trovera' VideoDownloader su questo PC (stessa logica di
# detect_ytdlp / detect_gallerydl / py_convert in engine.rs).
# Uso: tasto destro > Esegui con PowerShell, oppure:  powershell -ExecutionPolicy Bypass -File check-ambiente.ps1

function Probe($label, $exe, $argList) {
    try {
        $p = Start-Process -FilePath $exe -ArgumentList $argList -NoNewWindow -PassThru -Wait `
            -RedirectStandardOutput "$env:TEMP\vd_probe_out.txt" -RedirectStandardError "$env:TEMP\vd_probe_err.txt" -ErrorAction Stop
        $out = (Get-Content "$env:TEMP\vd_probe_out.txt" -Raw) + (Get-Content "$env:TEMP\vd_probe_err.txt" -Raw)
        $first = ($out -split "`n")[0].Trim()
        if ($p.ExitCode -eq 0) { Write-Host ("[OK]   {0,-28} {1}" -f $label, $first) -ForegroundColor Green }
        else { Write-Host ("[KO]   {0,-28} exit {1}: {2}" -f $label, $p.ExitCode, $first) -ForegroundColor Red }
    } catch {
        Write-Host ("[KO]   {0,-28} non trovato" -f $label) -ForegroundColor Red
    }
}

Write-Host "`n== Motori come li cerca l'app ==" -ForegroundColor Cyan
Probe "yt-dlp (PATH)"            "yt-dlp"     "--version"
Probe "python -m yt_dlp"         "python"     "-m yt_dlp --version"
Probe "gallery-dl (PATH)"        "gallery-dl" "--version"
Probe "python -m gallery_dl"     "python"     "-m gallery_dl --version"
Probe "ffmpeg"                   "ffmpeg"     "-version"
Probe "Pillow (python)"          "python"     "-c `"import PIL;print('Pillow',PIL.__version__)`""

Write-Host "`n== Trappole note ==" -ForegroundColor Cyan
$py = Get-Command python -ErrorAction SilentlyContinue
if ($py -and $py.Source -like "*WindowsApps*") {
    Write-Host "[ATT]  'python' e' l'alias del Microsoft Store ($($py.Source)): l'app non trovera' yt-dlp/Pillow installati con 'py -m pip'." -ForegroundColor Yellow
}
Probe "py launcher -m yt_dlp"    "py"         "-m yt_dlp --version"
Probe "py launcher Pillow"       "py"         "-c `"import PIL;print('Pillow',PIL.__version__)`""
Write-Host "`nSe 'py' funziona ma 'python' no, l'app fallisce pur avendo tutto installato." -ForegroundColor Yellow
