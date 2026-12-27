#!/bin/sh
# A concurrent fork can inherit a writer and make executing a fresh script fail
# with ETXTBSY. Let the shell read the test's script from its working directory.
exec /bin/sh ./script
