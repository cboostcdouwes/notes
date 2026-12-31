# The 0.0.5 server's gRPC interface, as this server offers it to 0.0.5's clients

The `.proto` files and `API_VERSION` are copies of `server/proto/` in the repository
`nl-polymx-ethercat`, branch `deploy/test-machine`, commit `6af956d`: the commit `../../polymx-machine/config-0.0.5/`
is from. They are not edited here: the interface is the one 0.0.5's clients were built for.

Another branch of that repository numbers the inputs and outputs of `io.proto` differently under
the same API version. A client built from it reads and switches other signals than it names.
