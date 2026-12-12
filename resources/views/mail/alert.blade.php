{{-- A plain-text view. The event text is not HTML, so it uses {!! !!}. AlertMail makes each value one line. --}}
{!! $headline !!}

{!! $summary !!}

@foreach ($facts as $label => $value)
{!! $label !!}: {!! $value !!}
@endforeach
@if ($url)

Open the issue: {!! $url !!}
@endif

You get this email because a rustybar alert rule sends to this address.
