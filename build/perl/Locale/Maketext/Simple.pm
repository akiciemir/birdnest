# Git for Windows ships Perl without this module, which OpenSSL's Configure loads.
package Locale::Maketext::Simple;

sub import {
    my $caller = caller;
    *{"${caller}::loc"} = sub {
        my $text = shift;
        $text =~ s/\[_(\d+)\]|%(\d+)/$_[($1 || $2) - 1]/ge;
        return $text;
    };
}

1;
