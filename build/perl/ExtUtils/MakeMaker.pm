# Stand-in for the one method IPC::Cmd needs; absent from Git for Windows Perl.
package ExtUtils::MakeMaker;

sub MM::maybe_command {
    my (undef, $file) = @_;
    for my $path ($file, "$file.exe") {
        return $path if -x $path && !-d $path;
    }
    return;
}

1;
