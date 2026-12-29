FAgent server for macOS
=======================

    ./fagent                      start; Ctrl-C stops it
    ./fagent --port 3900          another port (default 3847)
    ./fagent --data-root DIR      another place for the projects (default ~/.fagent)
    ./fagent --help               every option
    ./fagent --version

Viewer:      http://127.0.0.1:3847
MCP client:  { "url": "http://127.0.0.1:3847/mcp" }   (Streamable HTTP)

To have the command everywhere, link to it and keep this folder as it is:

    ln -s "$PWD/fagent" /usr/local/bin/fagent

This build is not signed with an Apple Developer ID. If macOS refuses to run it after a download
with a browser, compare the archive with SHA256SUMS of the release and then remove the mark that
the browser left:

    xattr -dr com.apple.quarantine .

The server and FAgent.app use the same projects in ~/.fagent, and only one of them can have them
open at a time.

Documentation: https://github.com/lucifer0x2/FAgent
