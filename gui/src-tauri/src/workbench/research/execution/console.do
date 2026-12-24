set more off
local __pl_root : environment PIPELINE_ARTIFACT_ROOT
local __pl_dir = c(pwd)
cd `"`__pl_root'"'
local __pl_i = 0
while 1 {
    local ++__pl_i
    local __pl_file `"`__pl_dir'/`__pl_i'"'
    capture confirm file `"`__pl_file'.run"'
    while _rc {
        capture confirm file `"`__pl_dir'/stop"'
        if !_rc {
            exit, clear
        }
        sleep 100
        capture confirm file `"`__pl_file'.run"'
    }
    capture erase `"`__pl_dir'/counter"'
    file open __pl_n using `"`__pl_dir'/counter"', write text
    file write __pl_n "`__pl_i'"
    file close __pl_n
    log using `"`__pl_file'.log"', text name(__pl_log)
    if `__pl_i' > 1 capture _return restore __pl_saved
    capture noisily include `"`__pl_file'.do"'
    local __pl_rc = _rc
    * Hold r() before anything below replaces it.
    capture _return hold __pl_saved
    * "macro drop _all" in the researcher's code clears these locals too.
    local __pl_dir : environment PIPELINE_CONSOLE_DIR
    file open __pl_n using `"`__pl_dir'/counter"', read text
    file read __pl_n __pl_i
    file close __pl_n
    local __pl_file `"`__pl_dir'/`__pl_i'"'
    * "log close _all" closed the command's log; the batch log has its output.
    capture log query __pl_log
    if _rc {
        file open __pl_c using `"`__pl_file'.closed"', write text
        file close __pl_c
    }
    if `__pl_rc' {
        display as error "r(`__pl_rc');"
    }
    capture log close __pl_log
    capture quietly graph dir, memory
    if !_rc {
        local __pl_names `"`r(list)'"'
        local __pl_n = 0
        foreach __pl_g of local __pl_names {
            if `__pl_n' >= 6 continue, break
            capture quietly graph display `__pl_g'
            if !_rc {
                capture quietly graph export `"`__pl_file'-`__pl_n'.png"', width(1200) replace
                if !_rc local ++__pl_n
            }
        }
    }
    local __pl_result = cond(`__pl_rc', "err", "ok")
    file open __pl_signal using `"`__pl_file'.`__pl_result'"', write text
    file close __pl_signal
}
exit, clear
