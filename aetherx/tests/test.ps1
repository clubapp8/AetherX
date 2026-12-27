param([Parameter(Mandatory)][string]$Bin, [string]$Name = "unknown", [int]$Timeout = 90, [int]$Port = 18190)
$Bin = (Resolve-Path $Bin).Path
$run = Join-Path $PSScriptRoot "run"          # one folder = one WARP identity
$out = Join-Path $PSScriptRoot ("results\{0}-{1}" -f $Name, (Get-Date -Format yyyyMMdd-HHmmss))
New-Item -ItemType Directory -Force $run, $out | Out-Null
$empty = Join-Path $run "empty.txt"; Set-Content $empty "" -NoNewline   # no interactive prompts
$methods = [ordered]@{
  "auto"        = "--masque --auto"
  "h3"          = "--masque"
  "h2"          = "--masque --h2"
  "h2-nosni"    = "--masque --h2 --masque-sni none"
  "h2-frag"     = "--masque --h2 --fragment"
  "h2-frag-tls" = "--masque --h2 --fragment --fragment-mode tls"
  "ech"         = "--masque --ech auto"
  "wg"          = "--wg"
  "gool"        = "--gool"
}
"method,result,seconds" | Set-Content "$out\summary.csv"
foreach ($m in $methods.Keys) {
  $a = "$($methods[$m]) --bind 127.0.0.1:$Port --ip v4 --scan balanced --no-quick-reconnect"
  $p = Start-Process $Bin -ArgumentList $a -WorkingDirectory $run -PassThru -NoNewWindow `
       -RedirectStandardInput $empty -RedirectStandardOutput "$out\$m.out.log" -RedirectStandardError "$out\$m.err.log"
  $sw = [Diagnostics.Stopwatch]::StartNew(); $res = "FAIL"
  try {
    while ($sw.Elapsed.TotalSeconds -lt $Timeout -and -not $p.HasExited) {
      $t = curl.exe -s -m 8 --socks5-hostname "127.0.0.1:$Port" https://www.cloudflare.com/cdn-cgi/trace
      if ($t -match "warp=(on|plus)") { $res = "OK"; break }
      Start-Sleep 2
    }
  } finally {
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; $p.WaitForExit() }
  }
  $line = "{0},{1},{2}" -f $m, $res, [int]$sw.Elapsed.TotalSeconds
  $line | Tee-Object -Append "$out\summary.csv"
}
Write-Host "Results: $out"
