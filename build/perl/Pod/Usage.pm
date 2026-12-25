# OpenSSL's configdata.pm imports this for --help only; absent from Git for Windows Perl.
package Pod::Usage;

sub import {
    my $caller = caller;
    *{"${caller}::pod2usage"} = sub { die "pod2usage is not available\n" };
}

1;
