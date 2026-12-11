set shell := ["bash", "-c"]

lint:
    [[ -n $BASH_VERSION ]] && ls *.md
