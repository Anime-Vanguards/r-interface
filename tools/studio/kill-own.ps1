# Ends processes that are the caller's own, and what those started (own-process.mjs, killOwn). SH_KILL_OWN: a JSON array of
# { pid, created, exe }; created and exe are what the process had when it was found to be ours (null: it is one the caller launched and
# still holds open). Each is held open first, so its number can't pass to another process; then its start time and program are checked, and it is
# ended through that hold. A number that belongs to another process now is skipped. A process counts as started by a held one when it names
# it as its parent and started after it. Prints { "ended": [{ "pid", "exe", "started" }], "skipped": [{ "pid", "why" }] }; one that is gone is
# in neither. SH_KILL_OWN_RECORD=1 only says whom it would end and touches nothing.
$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$held = @{}
$ended = New-Object System.Collections.ArrayList
$record = $env:SH_KILL_OWN_RECORD -eq "1"
$skipped = New-Object System.Collections.ArrayList
function Skip-Process($id, $why) { [void]$skipped.Add(@{ pid = [int]$id; why = $why }) }
function Stop-Own($id, $created, $exe) {
	if ($held.ContainsKey([int]$id)) { return }
	try { $p = [System.Diagnostics.Process]::GetProcessById([int]$id) } catch { return } # (gone)
	try { $null = $p.Handle; $start = $p.StartTime.ToUniversalTime() } catch {
		if (-not (Get-Process -Id $id -ErrorAction SilentlyContinue)) { return }
		Skip-Process $id "it can't be opened: $($_.Exception.InnerException.Message)"
		return
	}
	if ($created) {
		$was = [DateTime]::Parse($created, [System.Globalization.CultureInfo]::InvariantCulture, [System.Globalization.DateTimeStyles]::RoundtripKind).ToUniversalTime()
		if ([Math]::Abs(($start - $was).TotalMilliseconds) -gt 50) { Skip-Process $id "the number is another process's now, started $($start.ToString('o'))"; $p.Dispose(); return }
	}
	$now = try { $p.MainModule.FileName } catch { $null }
	if ($exe -and $now -and $now -ne $exe) { Skip-Process $id "the number is another program's now"; $p.Dispose(); return }
	$held[[int]$id] = @{ process = $p; start = $start }
	if (-not $record) {
		try { $p.Kill() } catch { if (-not $p.HasExited) { Skip-Process $id "it didn't end: $($_.Exception.Message)" }; return }
	}
	[void]$ended.Add(@{ pid = [int]$id; exe = $now; started = $start.ToString("o") })
}
# (a pipeline would hand the whole array on as one)
foreach ($t in (ConvertFrom-Json $env:SH_KILL_OWN)) { Stop-Own $t.pid $t.created $t.exe }
# what they started, and what that started while it was being ended: the held numbers can't pass on, so a parent's number is the parent
for ($round = 0; $round -lt 4 -and $held.Count; $round++) {
	$before = $held.Count
	$all = @(Get-CimInstance Win32_Process -Property ProcessId, ParentProcessId, CreationDate)
	do {
		$more = $held.Count
		foreach ($c in $all) {
			$parent = $held[[int]$c.ParentProcessId]
			if (-not $parent -or -not $c.CreationDate -or $held.ContainsKey([int]$c.ProcessId)) { continue }
			$at = $c.CreationDate.ToUniversalTime()
			if ($at -ge $parent.start.AddMilliseconds(-1)) { Stop-Own $c.ProcessId $at.ToString("o") $null }
		}
	} while ($held.Count -gt $more)
	if ($held.Count -eq $before) { break }
}
ConvertTo-Json -Compress -Depth 4 @{ ended = @($ended); skipped = @($skipped) }
