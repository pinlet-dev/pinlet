<# .SYNOPSIS
Serves the Pinlet reference fixtures on IPv4 loopback only.
#>
[CmdletBinding()]
param([ValidateRange(1024, 65535)] [int] $Port = 8765)

$ErrorActionPreference = 'Stop'
$root = Join-Path $PSScriptRoot '../docs/test-pages'
$pages = @('ticker', 'breakpoint', 'chat', 'dashboard', 'login', 'static')
$server = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, $Port)
$utf8 = [Text.UTF8Encoding]::new($false)
$server.Start()
Write-Host "Pinlet reference pages on http://127.0.0.1:$Port/"
try {
    while ($true) {
        $client = $server.AcceptTcpClient()
        try {
            $client.ReceiveTimeout = 1000
            $client.SendTimeout = 1000
            $stream = $client.GetStream()
            $headers = [Text.StringBuilder]::new()
            while ($headers.Length -lt 8192) {
                $byte = $stream.ReadByte()
                if ($byte -lt 0) { break }
                $null = $headers.Append([char]$byte)
                if ($headers.Length -ge 4 -and $headers.ToString($headers.Length - 4, 4) -eq "`r`n`r`n") { break }
            }
            $request = $headers.ToString()
            $status = '404 Not Found'
            $text = 'Not found'
            $extra = ''
            if ($request -match '^GET /([a-z-]+)(\.html)?(?:\?[^\s]*)? HTTP/1\.[01]') {
                $page = $Matches[1]
                if ($page -in $pages) {
                    $text = [IO.File]::ReadAllText((Join-Path $root "$page.html"))
                    $status = '200 OK'
                } elseif ($page -eq 'http-only') {
                    $status = '200 OK'
                    $text = 'Set'
                    $extra = "Set-Cookie: pinlet_http_only=demo; Path=/; HttpOnly; SameSite=Lax`r`n"
                } elseif ($page -eq 'login-status') {
                    $status = '200 OK'
                    $text = if ($request -match '(?im)^Cookie:.*\bpinlet_http_only=demo(?:;|\s|$)') { 'Present' } else { 'Missing' }
                }
            }
            $body = $utf8.GetBytes($text)
            $response = "HTTP/1.1 $status`r`nContent-Type: text/html; charset=utf-8`r`nContent-Length: $($body.Length)`r`nCache-Control: no-store`r`n${extra}Connection: close`r`n`r`n"
            $stream.Write([Text.Encoding]::ASCII.GetBytes($response))
            $stream.Write($body)
        } catch [IO.IOException] {
            # Browsers can cancel speculative connections before sending a request.
        } finally {
            $client.Dispose()
        }
    }
} finally {
    $server.Stop()
}
