//! Verified option tables for `git` 2.53.0 subcommands (built from `git <subcmd> -h`,
//! `--git-completion-helper-all` and the git man pages, and checked against the binary).
//!
//! Options omitted on purpose so the command stays unknown:
//! - remote command overrides: `--receive-pack` / `--exec` (`push`), `--upload-pack` /
//!   `--exec` (`pull`, `fetch`, `clone`, `ls-remote`), `--exec` (`archive`)
//! - `grep -O` / `--open-files-in-pager` (opens matching files in an editor / pager)
//! - `--pathspec-from-file` on commands that overwrite or delete files (`checkout`,
//!   `restore`, `rm`): the files touched come from that file, not the command line
//! - `apply --build-fake-ancestor` (writes an extra index file)
//! - `clone --bundle-uri` (fetches from an additional URL)
//! - `read-tree --index-output` / `--super-prefix`, `merge-tree --trivial-merge` /
//!   `--stdin`, `update-index` index-format and fsmonitor flags (plumbing modes outside
//!   the handler's scope)
//! - `cat-file --batch*` (stream protocol on stdin rather than a single object)
//! - `show-ref --exclude-existing` (reads stdin instead of listing repository refs)

use super::opts::Table;

// ------------------------------------------------------------------ shared rev & diff

/// Revision-walking options (`setup_revisions`, `git help rev-list` / `git help log`).
pub(super) const REV: Table = "\
    -n|--max-count= --skip= \
    --since= --after= --since-as-filter= --until= --before= --max-age= --min-age= \
    --author= --committer= --grep= --grep-reflog= --all-match --invert-grep \
    -i|--regexp-ignore-case --basic-regexp -E|--extended-regexp -F|--fixed-strings -P|--perl-regexp \
    --remove-empty --merges --no-merges --min-parents== --max-parents== \
    --no-min-parents --no-max-parents --first-parent --exclude-first-parent-only --show-pulls \
    --not --all --branches=? --tags=? --remotes=? --glob= --exclude= --exclude-hidden= \
    --reflog --alternate-refs --single-worktree --ignore-missing --stdin \
    --cherry-mark --cherry-pick --left-only --right-only --cherry \
    -g|--walk-reflogs --merge --boundary --simplify-by-decoration \
    --full-history --dense --sparse --simplify-merges --ancestry-path=? \
    --date-order --author-date-order --topo-order --reverse \
    --no-walk=? --do-walk --left-right --parents --children \
    --pretty=? --format== --tformat== --[no-]abbrev-commit --oneline \
    --encoding= --[no-]expand-tabs=? --[no-]notes=? --show-notes-by-default \
    --show-notes=? --[no-]standard-notes --[no-]show-signature \
    --relative-date --date= --graph --show-linear-break=? \
    --full-diff --log-size --[no-]follow --header --[no-]commit-header --timestamp \
    -m -c --cc --dd --remerge-diff --no-diff-merges --diff-merges= --combined-all-paths -t";

/// Diff options (`diff_opt_parse`, `git diff --git-completion-helper-all` & `git help diff`).
pub(super) const DIFF: Table = "\
    -p|-u|--patch -s|--no-patch -U|--unified=? -W|--[no-]function-context \
    --raw --patch-with-raw --patch-with-stat --numstat --shortstat \
    -X|--dirstat=? --cumulative --dirstat-by-file=? --check --summary \
    --name-only --name-status --stat=? --stat-width= --stat-name-width= \
    --stat-graph-width= --stat-count= --[no-]compact-summary --binary --[no-]full-index \
    --[no-]color=? --ws-error-highlight= --[no-]abbrev=? \
    --src-prefix= --dst-prefix= --line-prefix= --no-prefix --default-prefix \
    --inter-hunk-context= --output-indicator-new= --output-indicator-old= \
    --output-indicator-context= -z --output= \
    -B|--break-rewrites=? -M|--find-renames=? -D|--irreversible-delete \
    -C|--find-copies=? --[no-]find-copies-harder --no-renames --[no-]rename-empty -l= \
    --minimal -w|--ignore-all-space -b|--ignore-space-change \
    --ignore-space-at-eol --ignore-cr-at-eol --ignore-blank-lines \
    -I|--[no-]ignore-matching-lines= --[no-]indent-heuristic --patience --histogram \
    --diff-algorithm= --anchored= \
    --word-diff=? --word-diff-regex= --color-words=? \
    --[no-]color-moved=? --[no-]color-moved-ws= --[no-]relative=? \
    -a|--[no-]text --[no-]exit-code --[no-]quiet --[no-]ext-diff --[no-]textconv \
    --ignore-submodules=? --submodule=? --ita-invisible-in-index --ita-visible-in-index \
    -S= -G= --find-object= --pickaxe-all --pickaxe-regex \
    -O= --rotate-to= --skip-to= --diff-filter= --max-depth= -R --[no-]follow";

// ------------------------------------------------------------------ reading

pub(super) const STATUS: Table = "\
    -v|--[no-]verbose -s|--[no-]short -b|--[no-]branch --[no-]show-stash \
    --[no-]ahead-behind --[no-]porcelain=? --[no-]long -z|--[no-]null \
    -u|--[no-]untracked-files=? --[no-]ignored=? --[no-]ignore-submodules=? \
    --[no-]column=? --no-renames --renames -M|--find-renames=?";

pub(super) const LOG_CMD: Table = "\
    -q|--[no-]quiet --[no-]source --[no-]use-mailmap --[no-]mailmap \
    --clear-decorations --[no-]decorate-refs= --[no-]decorate-refs-exclude= \
    --[no-]decorate=? -L=";

pub(super) const DIFF_CMD: Table = "\
    --cached --staged --merge-base --no-index \
    -1|--base -2|--ours -3|--theirs -0 \
    -c --cc -m --combined-all-paths --remerge-diff --diff-merges= --no-diff-merges";

pub(super) const BLAME: Table = "\
    --[no-]incremental -b --[no-]root --[no-]show-stats --[no-]progress --[no-]score-debug \
    -f|--[no-]show-name -n|--[no-]show-number -p|--[no-]porcelain --[no-]line-porcelain \
    -c -t -l -s -e|--[no-]show-email -w --[no-]minimal --diff-algorithm= \
    --[no-]ignore-rev= --[no-]ignore-revs-file= --[no-]color-lines --[no-]color-by-age \
    -S= --[no-]contents= -C=? -M=? -L= --[no-]abbrev=?";

pub(super) const GREP: Table = "\
    --[no-]cached --no-index --index --[no-]untracked --[no-]exclude-standard \
    --[no-]recurse-submodules -v|--[no-]invert-match -i|--[no-]ignore-case \
    -w|--[no-]word-regexp -a|--[no-]text -I --[no-]textconv -r|--[no-]recursive \
    --max-depth= -E|--[no-]extended-regexp -G|--[no-]basic-regexp -F|--[no-]fixed-strings \
    -P|--[no-]perl-regexp -n|--[no-]line-number --[no-]column -h -H --[no-]full-name \
    -l|--[no-]files-with-matches --[no-]name-only -L|--[no-]files-without-match \
    -z|--[no-]null -o|--[no-]only-matching -c|--[no-]count --[no-]color=? \
    --[no-]break --[no-]heading -C|--[no-]context= -B|--before-context= \
    -A|--after-context= --[no-]threads= -p|--[no-]show-function -W|--[no-]function-context \
    -f= -e= --and --or --not -q|--[no-]quiet --[no-]all-match --[no-]ext-grep \
    -m|--[no-]max-count=";

pub(super) const REV_PARSE: Table = "\
    --parseopt --sq-quote --keep-dashdash --stop-at-non-option --stuck-long \
    --revs-only --no-revs --flags --no-flags \
    --default=^ --prefix=^ --resolve-git-dir=^ --git-path=^ \
    --verify -q|--quiet --sq --short=? --not --abbrev-ref=? \
    --symbolic --symbolic-full-name --output-object-format== \
    --all --branches=? --tags=? --remotes=? --glob== --exclude== --exclude-hidden== \
    --disambiguate== --local-env-vars --path-format== \
    --git-dir --git-common-dir --show-toplevel --show-superproject-working-tree \
    --shared-index-path --absolute-git-dir --is-inside-git-dir --is-inside-work-tree \
    --is-bare-repository --is-shallow-repository --show-cdup --show-prefix \
    --show-object-format=? --show-ref-format \
    --since== --after== --until== --before==";

pub(super) const LS_FILES: Table = "\
    -z -t -v -f -c|--[no-]cached -d|--[no-]deleted -m|--[no-]modified -o|--[no-]others \
    -i|--[no-]ignored -s|--[no-]stage -k|--[no-]killed --[no-]directory --[no-]eol \
    --[no-]empty-directory -u|--[no-]unmerged --[no-]resolve-undo \
    -x|--exclude= -X|--exclude-from= --[no-]exclude-per-directory= --exclude-standard \
    --full-name --[no-]recurse-submodules --[no-]error-unmatch --[no-]with-tree= \
    --[no-]abbrev=? --[no-]debug --[no-]deduplicate --[no-]sparse --format=";

pub(super) const LS_TREE: Table = "\
    -d -r -t -z -l|--long --name-only --name-status --object-only \
    --[no-]full-name --[no-]full-tree --format= --[no-]abbrev=?";

pub(super) const MERGE_BASE: Table = "\
    -a|--[no-]all --octopus --independent --is-ancestor --fork-point";

pub(super) const REV_LIST_CMD: Table = "\
    --objects --in-commit-order --objects-edge --objects-edge-aggressive \
    --indexed-objects --unpacked --[no-]object-names \
    --filter== --no-filter --filter-provided-objects --filter-print-omitted \
    --missing== --exclude-promisor-objects --disk-usage=? --count \
    --use-bitmap-index --progress= --bisect --bisect-vars --bisect-all -z --quiet";

pub(super) const DESCRIBE: Table = "\
    --[no-]contains --[no-]debug --[no-]all --[no-]tags --[no-]long --[no-]first-parent \
    --[no-]abbrev=? --[no-]exact-match --[no-]candidates= --[no-]match= --[no-]exclude= \
    --[no-]always --[no-]dirty=? --[no-]broken=?";

pub(super) const REFLOG_EXPIRE: Table = "\
    -n|--[no-]dry-run --[no-]rewrite --[no-]updateref --[no-]verbose \
    --expire= --expire-unreachable= --[no-]stale-fix --[no-]all --[no-]single-worktree";

pub(super) const REFLOG_DELETE: Table = "\
    -n|--[no-]dry-run --[no-]rewrite --[no-]updateref --[no-]verbose";

pub(super) const REFLOG_DROP: Table = "--[no-]all --[no-]single-worktree";

pub(super) const CHECK_IGNORE: Table = "\
    -q|--[no-]quiet -v|--[no-]verbose --[no-]stdin -z -n|--[no-]non-matching \
    --no-index --index";

pub(super) const CAT_FILE: Table = "\
    -e -p -t -s --[no-]use-mailmap --[no-]mailmap --[no-]follow-symlinks \
    --textconv --filters --[no-]path= --[no-]allow-unknown-type";

pub(super) const SYMBOLIC_REF: Table = "\
    -q|--[no-]quiet -d|--[no-]delete --[no-]short --[no-]recurse -m=";

pub(super) const FOR_EACH_REF: Table = "\
    -s|--[no-]shell -p|--[no-]perl --[no-]python --[no-]tcl --[no-]omit-empty \
    --[no-]count= --[no-]format= --[no-]start-after= --[no-]color=? --[no-]exclude= \
    --[no-]sort= --[no-]points-at= --merged=+ --no-merged=+ --contains=+ --no-contains=+ \
    --[no-]ignore-case --[no-]stdin --[no-]include-root-refs";

/// `shortlog` overrides `-n` (numbered, not max-count) and adds its own switches.
pub(super) const SHORTLOG_CMD: Table = "\
    -c|--[no-]committer -n|--[no-]numbered -s|--[no-]summary -e|--[no-]email \
    -w=? --[no-]group=";

pub(super) const CHERRY: Table = "--[no-]abbrev=? -v|--[no-]verbose";

// ------------------------------------------------------------------ changing the repo

pub(super) const ADD: Table = "\
    -n|--[no-]dry-run -v|--[no-]verbose -i|--[no-]interactive -p|--[no-]patch \
    -U|--unified= --inter-hunk-context= -e|--[no-]edit -f|--[no-]force -u|--[no-]update \
    --[no-]renormalize -N|--[no-]intent-to-add -A|--[no-]all --[no-]ignore-removal \
    --[no-]refresh --[no-]ignore-errors --[no-]ignore-missing --[no-]sparse \
    --[no-]chmod= --[no-]pathspec-from-file= --[no-]pathspec-file-nul \
    --[no-]warn-embedded-repo";

pub(super) const COMMIT: Table = "\
    -q|--[no-]quiet -v|--[no-]verbose -F|--[no-]file= --[no-]author= --[no-]date= \
    -m|--[no-]message= -c|--[no-]reedit-message= -C|--[no-]reuse-message= \
    --[no-]fixup= --[no-]squash= --[no-]reset-author --trailer= -s|--[no-]signoff \
    -t|--[no-]template= -e|--[no-]edit --[no-]cleanup= --[no-]status \
    -S|--[no-]gpg-sign=? -a|--[no-]all -i|--[no-]include --[no-]interactive \
    -p|--[no-]patch -U|--unified= --inter-hunk-context= -o|--[no-]only \
    -n|--no-verify --verify --[no-]dry-run --[no-]short --[no-]branch \
    --[no-]ahead-behind --[no-]porcelain --[no-]long -z|--[no-]null --[no-]amend \
    --no-post-rewrite --post-rewrite -u|--[no-]untracked-files=? \
    --[no-]pathspec-from-file= --[no-]pathspec-file-nul \
    --[no-]allow-empty --[no-]allow-empty-message";

pub(super) const CHECKOUT: Table = "\
    -b= -B= -l --[no-]guess --[no-]overlay -q|--[no-]quiet \
    --[no-]recurse-submodules=? --[no-]progress -m|--[no-]merge --[no-]conflict= \
    -d|--[no-]detach -t|--[no-]track=? -f|--[no-]force --[no-]orphan= \
    --[no-]overwrite-ignore --[no-]ignore-other-worktrees -2|--ours -3|--theirs \
    -p|--[no-]patch -U|--unified= --inter-hunk-context= --[no-]ignore-skip-worktree-bits";

pub(super) const SWITCH: Table = "\
    -c|--[no-]create= -C|--[no-]force-create= --[no-]guess --[no-]discard-changes \
    -q|--[no-]quiet --[no-]recurse-submodules=? --[no-]progress -m|--[no-]merge \
    --[no-]conflict= -d|--[no-]detach -t|--[no-]track=? -f|--[no-]force \
    --[no-]orphan= --[no-]overwrite-ignore --[no-]ignore-other-worktrees";

pub(super) const RESTORE: Table = "\
    -s|--[no-]source= -S|--[no-]staged -W|--[no-]worktree --[no-]ignore-unmerged \
    --[no-]overlay -q|--[no-]quiet --[no-]recurse-submodules=? --[no-]progress \
    -m|--[no-]merge --[no-]conflict= -2|--ours -3|--theirs -p|--[no-]patch \
    -U|--unified= --inter-hunk-context= --[no-]ignore-skip-worktree-bits";

pub(super) const BRANCH: Table = "\
    -v|--[no-]verbose -q|--[no-]quiet -t|--[no-]track=? -u|--[no-]set-upstream-to= \
    --[no-]unset-upstream --[no-]set-upstream --[no-]color=? -r|--remotes \
    --contains=+ --no-contains=+ --with=+ --without=+ --[no-]abbrev=? \
    -a|--all -d|--[no-]delete -D -m|--[no-]move -M --[no-]omit-empty \
    -c|--[no-]copy -C -l|--[no-]list --[no-]show-current --[no-]create-reflog \
    --[no-]edit-description -f|--[no-]force --merged=+ --no-merged=+ \
    --[no-]column=? --[no-]sort= --[no-]points-at= -i|--[no-]ignore-case \
    --[no-]recurse-submodules --[no-]format=";

pub(super) const MERGE: Table = "\
    -n --[no-]stat --[no-]summary --[no-]compact-summary --[no-]log=? \
    --[no-]squash --[no-]commit -e|--[no-]edit --[no-]cleanup= --[no-]ff --ff-only \
    --[no-]rerere-autoupdate --[no-]verify-signatures -s|--[no-]strategy= \
    -X|--[no-]strategy-option= -m|--[no-]message= -F|--file= --[no-]into-name= \
    -v|--[no-]verbose -q|--[no-]quiet --[no-]abort --[no-]quit --[no-]continue \
    --[no-]allow-unrelated-histories --[no-]progress -S|--[no-]gpg-sign=? \
    --[no-]autostash --[no-]overwrite-ignore --[no-]signoff --no-verify --verify";

pub(super) const REBASE: Table = "\
    --[no-]onto= --[no-]keep-base --no-verify --verify -q|--[no-]quiet -v|--[no-]verbose \
    -n|--no-stat --stat --[no-]signoff --[no-]committer-date-is-author-date \
    --[no-]reset-author-date -C= --[no-]ignore-whitespace --[no-]whitespace= \
    -f|--[no-]force-rebase --no-ff --ff --continue --skip --abort --quit \
    --edit-todo --show-current-patch --apply -m|--merge -i|--interactive \
    --[no-]rerere-autoupdate --empty= --[no-]autosquash --[no-]update-refs \
    -S|--[no-]gpg-sign=? --[no-]autostash -x|--[no-]exec= -r|--[no-]rebase-merges=? \
    --[no-]fork-point -s|--[no-]strategy= -X|--[no-]strategy-option= --[no-]root \
    --[no-]reschedule-failed-exec --[no-]reapply-cherry-picks \
    --[no-]allow-empty-message --[no-]ignore-date --[no-]keep-empty --[no-]preserve-merges";

pub(super) const RESET: Table = "\
    -q|--[no-]quiet --no-refresh --refresh --mixed --soft --hard --merge --keep \
    --[no-]recurse-submodules=? -p|--[no-]patch -U|--unified= --inter-hunk-context= \
    -N|--[no-]intent-to-add --[no-]pathspec-from-file= --[no-]pathspec-file-nul";

pub(super) const STASH_PUSH: Table = "\
    -k|--[no-]keep-index -S|--[no-]staged -p|--[no-]patch -U|--unified= \
    --inter-hunk-context= -q|--[no-]quiet -u|--[no-]include-untracked -a|--[no-]all \
    -m|--[no-]message= --[no-]pathspec-from-file= --[no-]pathspec-file-nul";

pub(super) const STASH_SAVE: Table = "\
    -k|--[no-]keep-index -S|--[no-]staged -p|--[no-]patch -U|--unified= \
    --inter-hunk-context= -q|--[no-]quiet -u|--[no-]include-untracked -a|--[no-]all \
    -m|--[no-]message=";

pub(super) const STASH_APPLY: Table = "-q|--[no-]quiet --[no-]index";
pub(super) const STASH_DROP: Table = "-q|--[no-]quiet";
pub(super) const STASH_SHOW: Table = "-u|--[no-]include-untracked --only-untracked";

pub(super) const TAG: Table = "\
    -l|--list -n=? -d|--delete -v|--verify -a|--[no-]annotate -m|--message= \
    -F|--[no-]file= --trailer= -e|--[no-]edit -s|--[no-]sign --[no-]cleanup= \
    -u|--[no-]local-user= -f|--[no-]force --[no-]create-reflog --[no-]column=? \
    --contains=+ --no-contains=+ --with=+ --without=+ --merged=+ --no-merged=+ \
    --[no-]omit-empty --[no-]sort= --[no-]points-at=+ --[no-]format= \
    --[no-]color=? -i|--[no-]ignore-case";

pub(super) const REMOTE_LIST: Table = "-v|--[no-]verbose";
pub(super) const REMOTE_ADD: Table = "\
    -f|--[no-]fetch --[no-]tags -t|--[no-]track= -m|--[no-]master= --[no-]mirror=?";
pub(super) const REMOTE_RENAME: Table = "--[no-]progress";
pub(super) const REMOTE_SET_URL: Table = "--[no-]push --[no-]add --[no-]delete";
pub(super) const REMOTE_SET_BRANCHES: Table = "--[no-]add";
pub(super) const REMOTE_GET_URL: Table = "--[no-]push --[no-]all";
pub(super) const REMOTE_SHOW: Table = "-n";
pub(super) const REMOTE_PRUNE: Table = "-n|--[no-]dry-run";
pub(super) const REMOTE_SET_HEAD: Table = "-a|--[no-]auto -d|--[no-]delete";
pub(super) const REMOTE_UPDATE: Table = "-p|--[no-]prune";

pub(super) const RM: Table = "\
    -n|--[no-]dry-run -q|--[no-]quiet --[no-]cached -f|--[no-]force -r \
    --[no-]ignore-unmatch --[no-]sparse";

pub(super) const MV: Table = "-v|--[no-]verbose -n|--[no-]dry-run -f|--[no-]force -k --[no-]sparse";

pub(super) const WORKTREE_ADD: Table = "\
    -f|--[no-]force -b= -B= --[no-]orphan -d|--[no-]detach --[no-]checkout \
    --[no-]lock --[no-]reason= -q|--[no-]quiet --[no-]track --[no-]guess-remote \
    --[no-]relative-paths";
pub(super) const WORKTREE_REMOVE: Table = "-f|--[no-]force";
pub(super) const WORKTREE_LIST: Table = "--[no-]porcelain -v|--[no-]verbose --[no-]expire= -z";
pub(super) const WORKTREE_PRUNE: Table = "-n|--[no-]dry-run -v|--[no-]verbose --[no-]expire=";
pub(super) const WORKTREE_MOVE: Table = "-f|--[no-]force --[no-]relative-paths";
pub(super) const WORKTREE_LOCK: Table = "--[no-]reason=";
pub(super) const WORKTREE_REPAIR: Table = "--[no-]relative-paths";

pub(super) const CHERRY_PICK: Table = "\
    --quit --continue --abort --skip --[no-]cleanup= -n|--no-commit --commit \
    -e|--[no-]edit -s|--[no-]signoff -m|--[no-]mainline= --[no-]rerere-autoupdate \
    --[no-]strategy= -X|--[no-]strategy-option= -S|--[no-]gpg-sign=? -x --[no-]ff \
    --[no-]allow-empty --[no-]allow-empty-message --[no-]keep-redundant-commits --empty=";

pub(super) const REVERT: Table = "\
    --quit --continue --abort --skip --[no-]cleanup= -n|--no-commit --commit \
    -e|--[no-]edit -s|--[no-]signoff -m|--[no-]mainline= --[no-]rerere-autoupdate \
    --[no-]strategy= -X|--[no-]strategy-option= -S|--[no-]gpg-sign=? --[no-]reference";

pub(super) const CLEAN: Table = "\
    -q|--[no-]quiet -n|--[no-]dry-run -f|--[no-]force -i|--[no-]interactive \
    -d -e|--exclude= -x -X";

pub(super) const CONFIG_LOC: Table = "\
    --[no-]global --[no-]system --[no-]local --[no-]worktree -f|--[no-]file= --[no-]blob=";

pub(super) const CONFIG_TYPE: Table = "\
    -t|--[no-]type= --bool --int --bool-or-int --bool-or-str --path --expiry-date";

pub(super) const CONFIG_DISPLAY: Table = "\
    -z|--[no-]null --[no-]name-only --[no-]show-origin --[no-]show-scope \
    --[no-]show-names --[no-]includes";

pub(super) const CONFIG_LEGACY: Table = "\
    -l|--[no-]list --[no-]get --[no-]get-all --[no-]get-regexp --[no-]get-urlmatch \
    --[no-]get-color --[no-]get-colorbool --[no-]replace-all --[no-]add \
    --[no-]unset --[no-]unset-all --[no-]rename-section --[no-]remove-section \
    -e|--[no-]edit --[no-]default= --[no-]fixed-value --[no-]comment= --[no-]append";

pub(super) const CONFIG_GET: Table = "\
    --[no-]all --[no-]regexp --[no-]value= --[no-]fixed-value --[no-]url= --[no-]default=";

pub(super) const CONFIG_SET: Table = "\
    --[no-]all --[no-]value= --[no-]fixed-value --[no-]comment= --[no-]append";

pub(super) const CONFIG_UNSET: Table = "--[no-]all --[no-]value= --[no-]fixed-value";

pub(super) const INIT: Table = "\
    --[no-]template= --[no-]bare --shared=? -q|--[no-]quiet \
    --[no-]separate-git-dir= -b|--[no-]initial-branch= \
    --[no-]object-format= --[no-]ref-format=";

pub(super) const APPLY: Table = "\
    --exclude= --include= -p= --no-add --add --[no-]stat --[no-]numstat --[no-]summary \
    --[no-]check --[no-]index -N|--[no-]intent-to-add --[no-]cached --[no-]unsafe-paths \
    --[no-]apply -3|--[no-]3way --ours --theirs --union -z -C= --[no-]whitespace= \
    --[no-]ignore-space-change --[no-]ignore-whitespace -R|--[no-]reverse \
    --[no-]unidiff-zero --[no-]reject --[no-]allow-overlap -v|--[no-]verbose \
    -q|--[no-]quiet --[no-]inaccurate-eof --[no-]recount --[no-]directory= \
    --[no-]allow-empty --[no-]allow-binary-replacement --[no-]binary";

pub(super) const BISECT_START: Table =
    "--no-checkout --first-parent --term-old= --term-bad= --term-new= --term-good=";

// ------------------------------------------------------------------ network & packaging

pub(super) const PUSH: Table = "\
    -v|--[no-]verbose -q|--[no-]quiet --[no-]repo= --[no-]all --[no-]branches \
    --[no-]mirror -d|--[no-]delete --[no-]tags -n|--[no-]dry-run --[no-]porcelain \
    -f|--[no-]force --[no-]force-with-lease=? --[no-]force-if-includes \
    --[no-]recurse-submodules= --[no-]thin -u|--[no-]set-upstream --[no-]progress \
    --[no-]prune --no-verify --verify --[no-]follow-tags --[no-]signed=? \
    --[no-]atomic -o|--[no-]push-option= -4|--ipv4 -6|--ipv6";

pub(super) const PULL: Table = "\
    -v|--[no-]verbose -q|--[no-]quiet --[no-]progress --[no-]recurse-submodules=? \
    -r|--[no-]rebase=? -n --[no-]stat --[no-]summary --[no-]compact-summary \
    --[no-]log=? --[no-]signoff=? --[no-]squash --[no-]commit --[no-]edit \
    --[no-]cleanup= --[no-]ff --ff-only --[no-]verify --[no-]verify-signatures \
    --[no-]autostash -s|--[no-]strategy= -X|--[no-]strategy-option= \
    -S|--[no-]gpg-sign=? --[no-]allow-unrelated-histories --[no-]all -a|--[no-]append \
    -f|--[no-]force -t|--[no-]tags -p|--[no-]prune -j|--[no-]jobs=? --[no-]dry-run \
    -k|--[no-]keep --[no-]depth= --[no-]shallow-since= --[no-]shallow-exclude= \
    --[no-]deepen= --unshallow --[no-]update-shallow --refmap= -o|--[no-]server-option= \
    -4|--[no-]ipv4 -6|--[no-]ipv6 --[no-]negotiation-tip= --[no-]show-forced-updates \
    --[no-]set-upstream";

pub(super) const FETCH: Table = "\
    -v|--[no-]verbose -q|--[no-]quiet --[no-]all --[no-]set-upstream -a|--[no-]append \
    --[no-]atomic -f|--[no-]force -m|--[no-]multiple -t|--[no-]tags -n -j|--[no-]jobs= \
    --[no-]prefetch -p|--[no-]prune -P|--[no-]prune-tags --[no-]recurse-submodules=? \
    --[no-]dry-run --[no-]porcelain --[no-]write-fetch-head -k|--[no-]keep \
    -u|--[no-]update-head-ok --[no-]progress --[no-]depth= --[no-]shallow-since= \
    --[no-]shallow-exclude= --[no-]deepen= --unshallow --refetch --[no-]update-shallow \
    --refmap= -o|--[no-]server-option= -4|--ipv4 -6|--ipv6 --[no-]negotiation-tip= \
    --[no-]negotiate-only --[no-]filter= --[no-]auto-maintenance --[no-]auto-gc \
    --[no-]show-forced-updates --[no-]write-commit-graph --[no-]stdin \
    --[no-]recurse-submodules-default= --[no-]submodule-prefix=";

pub(super) const CLONE: Table = "\
    -v|--[no-]verbose -q|--[no-]quiet --[no-]progress --[no-]reject-shallow \
    -n|--no-checkout --checkout --[no-]bare --[no-]mirror -l|--[no-]local \
    --no-hardlinks --hardlinks -s|--[no-]shared --[no-]recurse-submodules=? \
    --[no-]recursive=? -j|--[no-]jobs= --[no-]template= --[no-]reference= \
    --[no-]reference-if-able= --[no-]dissociate -o|--[no-]origin= -b|--[no-]branch= \
    --[no-]revision= --[no-]depth= --[no-]shallow-since= --[no-]shallow-exclude= \
    --[no-]single-branch --[no-]tags --[no-]shallow-submodules \
    --[no-]separate-git-dir= --[no-]ref-format= -c|--[no-]config= \
    --[no-]server-option= -4|--ipv4 -6|--ipv6 --[no-]filter= \
    --[no-]also-filter-submodules --[no-]remote-submodules --[no-]sparse --[no-]naked";

pub(super) const LS_REMOTE: Table = "\
    -q|--[no-]quiet -t|--[no-]tags -b|--[no-]branches -h|--[no-]heads --[no-]refs \
    --[no-]get-url --[no-]sort= --[no-]exit-code --[no-]symref -o|--[no-]server-option=";

pub(super) const SUBMODULE_PRE: Table = "-q|--[no-]quiet --[no-]cached";
pub(super) const SUBMODULE_STATUS: Table = "-q|--[no-]quiet --[no-]cached --[no-]recursive";
pub(super) const SUBMODULE_INIT: Table = "-q|--[no-]quiet";
pub(super) const SUBMODULE_SYNC: Table = "-q|--[no-]quiet --[no-]recursive";
pub(super) const SUBMODULE_UPDATE: Table = "\
    -f|--[no-]force --[no-]init --[no-]remote --[no-]recursive -N|--no-fetch --fetch \
    --[no-]checkout -m|--[no-]merge -r|--[no-]rebase --[no-]reference= \
    --[no-]ref-format= --[no-]dissociate --[no-]depth= -j|--[no-]jobs= \
    --[no-]recommend-shallow -q|--[no-]quiet --[no-]progress --[no-]require-init \
    --[no-]single-branch --[no-]filter=";
pub(super) const SUBMODULE_ADD: Table = "\
    -b|--[no-]branch= -f|--[no-]force -q|--[no-]quiet --[no-]progress \
    --[no-]reference= --[no-]ref-format= --[no-]dissociate --[no-]name= --[no-]depth=";

pub(super) const FORMAT_PATCH_CMD: Table = "\
    -n|--numbered -N|--no-numbered -s|--[no-]signoff --[no-]stdout \
    --[no-]cover-letter --[no-]numbered-files --[no-]suffix= --[no-]start-number= \
    -v|--[no-]reroll-count= --[no-]filename-max-length= --[no-]rfc=? \
    --[no-]cover-from-description= --[no-]description-file= --subject-prefix= \
    -o|--output-directory= -k|--keep-subject --no-binary --binary --[no-]zero-commit \
    --[no-]ignore-if-in-upstream -p|--no-stat --[no-]add-header= --[no-]to= --[no-]cc= \
    --[no-]from=? --[no-]in-reply-to= --[no-]attach=? --inline=? --[no-]thread=? \
    --[no-]signature= --[no-]base= --[no-]signature-file= -q|--[no-]quiet \
    --[no-]progress --[no-]interdiff= --[no-]range-diff= --[no-]creation-factor= \
    --[no-]force-in-body-from";

pub(super) const ARCHIVE: Table = "\
    --[no-]format= --[no-]prefix= --[no-]add-file= --[no-]add-virtual-file= \
    -o|--[no-]output= --[no-]worktree-attributes -v|--[no-]verbose --mtime= \
    -0 -1 -2 -3 -4 -5 -6 -7 -8 -9 -l|--[no-]list --[no-]remote=";

// ------------------------------------------------------------------ plumbing & misc

pub(super) const BUNDLE_CREATE: Table = "\
    -q|--[no-]quiet --[no-]progress --[no-]version= --all --branches --tags --remotes \
    --[no-]all-progress --[no-]all-progress-implied";
pub(super) const BUNDLE_VERIFY: Table = "-q|--[no-]quiet";
pub(super) const BUNDLE_UNBUNDLE: Table = "--[no-]progress";

pub(super) const MERGE_TREE: Table = "\
    --write-tree --[no-]messages --quiet -z --name-only --allow-unrelated-histories \
    --[no-]merge-base= -X|--[no-]strategy-option=";

pub(super) const HASH_OBJECT: Table = "\
    -t= -w --[no-]stdin --[no-]stdin-paths --no-filters --filters \
    --[no-]literally --[no-]path=";

pub(super) const WRITE_TREE: Table = "--[no-]missing-ok --[no-]prefix= --[no-]ignore-cache-tree";

pub(super) const COMMIT_TREE: Table = "-p= -m= -F= -S|--[no-]gpg-sign=?";

pub(super) const UPDATE_INDEX: Table = "\
    -q --[no-]ignore-submodules --[no-]add --[no-]replace --[no-]remove --[no-]unmerged \
    --refresh --really-refresh --cacheinfo=^ --chmod= \
    --assume-unchanged --no-assume-unchanged --skip-worktree --no-skip-worktree \
    --[no-]ignore-skip-worktree-entries --[no-]info-only --[no-]force-remove \
    -z --stdin --index-info --unresolve -g|--again --[no-]ignore-missing \
    --[no-]verbose --clear-resolve-undo";

pub(super) const UPDATE_REF: Table = "\
    -m= -d --no-deref --deref -z --[no-]stdin --[no-]create-reflog -0|--[no-]batch-updates";

pub(super) const READ_TREE: Table = "\
    --[no-]empty -v|--[no-]verbose -m --[no-]trivial --[no-]aggressive --[no-]reset \
    --prefix= -u --exclude-per-directory= -i -n|--[no-]dry-run \
    --no-sparse-checkout --sparse-checkout --[no-]debug-unpack \
    --[no-]recurse-submodules=? -q|--[no-]quiet";

pub(super) const SPARSE_INIT: Table = "--[no-]cone --[no-]sparse-index";
pub(super) const SPARSE_SET: Table = "--[no-]cone --[no-]sparse-index --skip-checks --stdin";
pub(super) const SPARSE_ADD: Table = "--skip-checks --stdin";

pub(super) const SHOW_REF: Table = "\
    --[no-]tags --[no-]branches --[no-]heads --[no-]exists --[no-]verify --[no-]head \
    -d|--[no-]dereference -s|--[no-]hash=? --[no-]abbrev=? -q|--[no-]quiet";

pub(super) const FSCK: Table = "\
    -v|--[no-]verbose --[no-]unreachable --[no-]dangling --[no-]tags --[no-]root \
    --[no-]cache --[no-]reflogs --[no-]full --[no-]connectivity-only --[no-]strict \
    --[no-]lost-found --[no-]progress --[no-]name-objects --[no-]references";

pub(super) const GC: Table = "\
    -q|--[no-]quiet --[no-]prune=? --[no-]cruft --max-cruft-size= --[no-]aggressive \
    --[no-]auto --[no-]detach --[no-]force --[no-]keep-largest-pack --[no-]expire-to= \
    --[no-]skip-foreground-tasks";

pub(super) const VERSION: Table = "--[no-]build-options";

pub(super) const HELP: Table = "\
    -a|--all --[no-]external-commands --[no-]aliases -m|--[no-]man -w|--[no-]web \
    -i|--[no-]info -v|--[no-]verbose -g|--guides --user-interfaces \
    --developer-interfaces -c|--config";
