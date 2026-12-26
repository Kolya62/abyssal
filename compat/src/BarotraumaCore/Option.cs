// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

using System;
using System.Diagnostics.CodeAnalysis;

namespace Barotrauma;

/// <summary>Something or nothing.</summary>
public readonly struct Option<T> where T : notnull
{
    private readonly bool there;
    // Mods read it directly, under this name.
    private readonly T? value;

    private Option(T value) => (there, this.value) = (true, value);

    public static Option<T> Some(T value) => new(value);
    public static Option<T> None() => default;

    public bool IsSome() => there;
    public bool IsNone() => !there;

    public bool TryUnwrap([NotNullWhen(true)] out T? output)
    {
        output = value;
        return there;
    }

    public bool TryUnwrap<T1>([NotNullWhen(true)] out T1? output) where T1 : T
    {
        output = there && value is T1 one ? one : default;
        return output is not null;
    }

    public Option<TResult> Select<TResult>(Func<T, TResult> selector) where TResult : notnull =>
        there ? Option<TResult>.Some(selector(value!)) : default;
    public T Fallback(T fallback) => there ? value! : fallback;

    public override string ToString() => there ? $"Some({value})" : "None";

    public static implicit operator Option<T>(Option.UnspecifiedNone none) => default;
}

public static class Option
{
    /// <summary>Nothing of any type.</summary>
    public readonly struct UnspecifiedNone { }

    public static UnspecifiedNone None => default;
    public static Option<T> Some<T>(T value) where T : notnull => Option<T>.Some(value);
}
