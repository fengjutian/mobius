
    # The editor needs to know when a command is done and how it went.
    # The sequences are the ones VS Code uses.
    function global:prompt {
        $codeweaverExitCode = $global:?
        $global:LASTEXITCODE = $global:?
        $escape = [char]27
        $bell = [char]7
        "$escape]633;D;$codeweaverExitCode$bell" +
        "$escape]633;A$bell" +
        "$escape]633;P;Cwd=$($pwd.Path)$bell" +
        $prompt
    }
    