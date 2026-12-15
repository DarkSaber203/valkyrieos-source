export PATH="$HOME/.local/bin:/usr/local/bin:$PATH"
alias ls='ls --color=auto'
alias grep='grep --color=auto'
alias fetch='fastfetch'

# Persistent command history across Konsole tabs and reboots
HISTFILE="${ZDOTDIR:-$HOME}/.zsh_history"
HISTSIZE=10000
SAVEHIST=10000
setopt APPEND_HISTORY INC_APPEND_HISTORY SHARE_HISTORY HIST_IGNORE_DUPS HIST_IGNORE_SPACE

PROMPT='%F{#88C0D0}%n%f%F{#A3B1C2}@%m%f %F{#ECEFF4}%~%f %F{#8FBCBB}❯%f '

# The system's facts each time a terminal opens.
if [[ -o interactive ]] && command -v fastfetch >/dev/null 2>&1; then
  fastfetch
fi
