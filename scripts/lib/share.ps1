# share.ps1 - where the local Fractadyne share is, resolved one way for every script that uses it
# (hygiene stage 6, SCR-11: four scripts hard-coded `D:\share\Fractadyne`, two of them ahead of the
# environment). Dot-source it, then:
#
#   $Share = Resolve-FractadyneShare $Share      # the parameter wins, then FRACTADYNE_SHARE, then D:
#
# Each candidate is only ever tested with Test-Path: a drive that does not exist is skipped, not
# an error ("Cannot find drive" on a machine without D:).
function Resolve-FractadyneShare {
    param([string]$Explicit)
    foreach ($c in @($Explicit, $env:FRACTADYNE_SHARE, "D:\share\Fractadyne") | Where-Object { $_ }) {
        if (Test-Path -LiteralPath $c -ErrorAction SilentlyContinue) { return $c }
    }
    return $null
}
