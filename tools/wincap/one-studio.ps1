# Dot-sourced by the scripts that take a Studio by its window title (capture, resize, posted mouse messages). When several Studios have -Title in
# their title, nothing says which one is meant: a picture of the wrong one looks like a real result, and the other may be the one somebody
# works in. So the script ends with exit code 2 and says which processes they are. Needs WinCapture.cs loaded.
function Assert-OneStudio([string]$Title) {
	$owners = [WinCapture]::Owners($Title)
	if ($owners.Count -lt 2) { return }
	[Console]::Error.WriteLine("several Studios have '$Title' in their window title (processes $($owners -join ', ')), so none is taken: close all but one, or name more of the title")
	exit 2
}
