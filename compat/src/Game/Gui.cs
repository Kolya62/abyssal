// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

// The windows of mods (`docs/specs/lua-mods.md` §11): each control has a number at the simulation's side, which passes
// it on to the interface. What cannot be shown there is accepted and does nothing.

using System;
using System.Collections.Generic;
using System.Linq;
using System.Xml.Linq;
using Abyssal.Compat;
using Microsoft.Xna.Framework;
using Microsoft.Xna.Framework.Graphics;
using Microsoft.Xna.Framework.Input;

namespace Barotrauma;

/// <summary>Where a control lies in the one around it.</summary>
public class RectTransform
{
    internal GUIComponent? Of;
    internal Vector2 Relative = Vector2.One;
    internal Point? Absolute;
    internal readonly Anchor Anchor;
    internal readonly Pivot? Pivot;
    internal Vector2 Offset;
    internal Point Shift;
    internal Point? Min;
    internal Point? Max;
    private RectTransform? parent;

    public RectTransform(
        Vector2 relativeSize, RectTransform? parent, Anchor anchor = Anchor.TopLeft, Pivot? pivot = null,
        Point? minSize = null, Point? maxSize = null, ScaleBasis scaleBasis = ScaleBasis.Normal) =>
        (Relative, this.parent, Anchor, Pivot, Min, Max) = (relativeSize, parent, anchor, pivot, minSize, maxSize);

    public RectTransform(
        Point absoluteSize, RectTransform? parent = null, Anchor anchor = Anchor.TopLeft, Pivot? pivot = null,
        ScaleBasis scaleBasis = ScaleBasis.Normal, bool isFixedSize = false) =>
        (Absolute, this.parent, Anchor, Pivot) = (absoluteSize, parent, anchor, pivot);

    public GUIComponent? GUIComponent => Of;

    /// <summary>A place as elements of the content describe it.</summary>
    public static RectTransform Load(XElement element, RectTransform? parent, Anchor defaultAnchor = Anchor.TopLeft)
    {
        ContentXElement of = new(element);
        var anchor = Enum.TryParse<Anchor>(of.GetAttributeString("anchor", ""), true, out var named) ? named : defaultAnchor;
        Pivot? pivot = Enum.TryParse<Pivot>(of.GetAttributeString("pivot", ""), true, out var turned) ? turned : null;
        static Point? Size(Vector2 v) => v == Vector2.Zero ? null : v.ToPoint();
        var (least, most) = (Size(of.GetAttributeVector2("minsize", default)), Size(of.GetAttributeVector2("maxsize", default)));
        var whole = of.GetAttributeVector2("absolutesize", default);
        RectTransform made = whole == Vector2.Zero
            ? new(of.GetAttributeVector2("relativesize", Vector2.One), parent, anchor, pivot, least, most)
            : new(whole.ToPoint(), parent, anchor, pivot) { Min = least, Max = most };
        (made.Offset, made.Shift) = (of.GetAttributeVector2("relativeoffset", default), of.GetAttributeVector2("absoluteoffset", default).ToPoint());
        return made;
    }
    public Point MinSize
    {
        get => Min ?? Point.Zero;
        set => Tell("min_size", (Min = value).Value.ToVector2());
    }
    public Point MaxSize
    {
        get => Max ?? new(int.MaxValue, int.MaxValue);
        set => Tell("max_size", (Max = value).Value.ToVector2());
    }
    public Rectangle Rect => Of?.Rect ?? Rectangle.Empty;

    public RectTransform? Parent
    {
        get => parent;
        set => Tell("parent", (parent = value)?.Of?.Number);
    }
    public Vector2 RelativeSize
    {
        get => Relative;
        set => Tell("relative_size", Relative = value);
    }
    public Point NonScaledSize
    {
        get => Rect.Size == Point.Zero && Absolute is { } size ? size : Rect.Size;
        set => Resize(value);
    }
    public Vector2 RelativeOffset
    {
        get => Offset;
        set => Tell("relative_offset", Offset = value);
    }
    public Point AbsoluteOffset
    {
        get => Shift;
        set => Tell("absolute_offset", (Shift = value).ToVector2());
    }

    public void Resize(Point absoluteSize, bool resizeChildren = true)
    {
        Absolute = absoluteSize;
        Tell("absolute_size", absoluteSize.ToVector2());
    }
    public void Resize(Vector2 relativeSize, bool resizeChildren = true) => RelativeSize = relativeSize;

    private void Tell(string what, object? value)
    {
        if (Of is not null) { Sim.Ask("gui.place", Of.Number, what, value); }
    }
}

/// <summary>The whole screen.</summary>
public class GUICanvas : RectTransform
{
    internal static readonly GUICanvas Instance = new();
    private GUICanvas() : base(Vector2.One, null) { }
}

public class GUIColor
{
    private readonly Color color;
    internal GUIColor(Color color) => this.color = color;
    public Color Value => color;
    public static implicit operator Color(GUIColor reference) => reference.color;
}

public enum ForceUpperCase { Inherit, No, Yes }

public readonly record struct Strikethrough(Color? Color = null, float Thickness = 2, float Expand = 0);

public class GUIFont
{
    public void DrawString(
        SpriteBatch sb, string text, Vector2 position, Color color, ForceUpperCase forceUpperCase = ForceUpperCase.Inherit, bool italics = false,
        Strikethrough? strikethrough = null) =>
        DrawString(sb, text, position, color, 0.0f, Vector2.Zero, 1.0f, SpriteEffects.None, 0.0f);
    public void DrawString(
        SpriteBatch sb, string text, Vector2 position, Color color, float rotation, Vector2 origin, float scale, SpriteEffects spriteEffects,
        float layerDepth, Alignment alignment = Alignment.TopLeft, ForceUpperCase forceUpperCase = ForceUpperCase.Inherit) =>
        sb.Add(new(null, position, null, color, rotation, origin, new(scale, scale), spriteEffects, layerDepth, text, Name));

    internal readonly string Name;
    internal GUIFont(string name) => Name = name;

    public float LineHeight => Sim.Number(Sim.Ask("gui.line_height", Name));
    public Vector2 MeasureString(LocalizedString str, bool removeExtraSpacing = false) =>
        Sim.Point(Sim.Ask("gui.measure", Name, str.Value));
}

public static class GUIStyle
{
    // The style of the player's packages decides; these are read when mods start.
    private static GUIColor Read(string name) =>
        Sim.Ask("gui.color", name) is object?[] c && c.Length == 4
            ? new(new Color((int)Sim.Number(c[0]), (int)Sim.Number(c[1]), (int)Sim.Number(c[2]), (int)Sim.Number(c[3])))
            : new(Color.White);

    public static readonly GUIFont Font = new("Font");
    public static readonly GUIFont SmallFont = new("SmallFont");
    public static readonly GUIFont LargeFont = new("LargeFont");
    public static readonly GUIFont SubHeadingFont = new("SubHeadingFont");
    public static readonly GUIFont HotkeyFont = new("HotkeyFont");

    public static readonly GUIColor Red = Read("Red");
    public static readonly GUIColor Green = Read("Green");
    public static readonly GUIColor Orange = Read("Orange");
    public static readonly GUIColor TextColorNormal = Read("TextColorNormal");
    public static readonly GUIColor TextColorBright = Read("TextColorBright");
}

public abstract class GUIComponent
{
    private static readonly Dictionary<int, GUIComponent> known = new();

    internal readonly int Number;
    private readonly List<GUIComponent> children = [];

    public object? UserData;
    public bool CanBeFocused = true;

    /// <summary>One of a mod's own kind: a bare frame.</summary>
    protected GUIComponent(string? style, RectTransform rectT) : this("Own", rectT, style) { }

    /// <summary>Each tick, for the kinds mods have made themselves.</summary>
    protected virtual void Update(float deltaTime) { }
    protected virtual void Draw(SpriteBatch spriteBatch) { }

    private protected GUIComponent(string kind, RectTransform place, string? style, params object?[] more)
    {
        RectTransform = place;
        place.Of = this;
        place.Parent?.Of?.children.Add(this);
        object?[] at =
        [
            place.Parent?.Of?.Number, place.Relative, place.Absolute?.ToVector2(), place.Anchor.ToString(),
            place.Pivot?.ToString(), place.Min?.ToVector2(), place.Max?.ToVector2(), place.Offset, place.Shift.ToVector2(),
        ];
        Number = (int)Sim.Number(Sim.Ask("gui.make", kind, at, string.IsNullOrEmpty(style) ? null : style, more));
        known[Number] = this;
    }

    /// <summary>One the interface has made: a part of the pause menu.</summary>
    private protected GUIComponent(int number, RectTransform place)
    {
        (Number, RectTransform) = (number, place);
        place.Of = this;
        place.Parent?.Of?.children.Add(this);
        known[number] = this;
    }

    /// <summary>Another view of a control: what happens to it is told to the control itself.</summary>
    private protected GUIComponent(GUIComponent of)
    {
        (Number, RectTransform) = (of.Number, new(Vector2.One, null));
        RectTransform.Of = this;
    }

    internal static GUIComponent? At(int number) => known.GetValueOrDefault(number);
    internal static void Forget() => known.Clear();
    /// <summary>It has gone with all that is in it.</summary>
    internal void ForgetIt()
    {
        known.Remove(Number);
        foreach (var child in children) { child.ForgetIt(); }
    }

    private protected void Set(string what, object? value) => Sim.Ask("gui.set", Number, what, value);
    private protected object? Get(string what) => Sim.Ask("gui.get", Number, what);
    private protected static object?[] Parts(Color c) => [c.R, c.G, c.B, c.A];

    /// <summary>The player has done something to it; <c>deed</c> as in <c>windows.rs</c>.</summary>
    internal virtual void Done(string deed, object? value) { }

    public RectTransform RectTransform { get; }
    public GUIComponent? Parent => RectTransform.Parent?.Of;
    public IEnumerable<GUIComponent> Children => children;
    public IEnumerable<GUIComponent> GetAllChildren() => children.SelectMany(c => c.GetAllChildren().Prepend(c));

    public virtual Rectangle Rect
    {
        get
        {
            var r = Get("rect") as object?[] ?? [];
            return r.Length == 4
                ? new((int)Sim.Number(r[0]), (int)Sim.Number(r[1]), (int)Sim.Number(r[2]), (int)Sim.Number(r[3]))
                : Rectangle.Empty;
        }
    }

    public virtual bool Enabled
    {
        get => Sim.Flag(Get("enabled"));
        set => Set("enabled", value);
    }
    public bool Visible
    {
        get => Sim.Flag(Get("visible"));
        set => Set("visible", value);
    }
    public virtual bool Selected
    {
        get => Sim.Flag(Get("selected"));
        set => Set("selected", value);
    }
    public virtual Color Color
    {
        get => Color.White;
        set => Set("color", Parts(value));
    }
    // The looks under the mouse come from the style.
    public virtual Color HoverColor { get; set; }
    public virtual Color SelectedColor { get; set; }
    public virtual RichString ToolTip
    {
        get => Sim.Text(Get("tooltip"));
        set => Set("tooltip", value?.ToString());
    }
    public virtual GUIFont Font { get; set; } = GUIStyle.Font;

    public void ClearChildren()
    {
        foreach (var child in children.ToArray()) { RemoveChild(child); }
    }

    public virtual void RemoveChild(GUIComponent? child)
    {
        if (child is null || !children.Remove(child)) { return; }
        Sim.Ask("gui.remove", child.Number);
        foreach (var gone in child.GetAllChildren().Prepend(child).ToArray()) { known.Remove(gone.Number); }
    }

    /// <summary>The windows that are shown in the next picture: whoever wants one says so each time.</summary>
    internal static readonly List<GUIComponent> Shown = [];

    public virtual void AddToGUIUpdateList(bool ignoreChildren = false, int order = 0)
    {
        if (!Shown.Contains(this)) { Shown.Add(this); }
    }
    public void RemoveFromGUIUpdateList(bool alsoChildren = true) => Shown.Remove(this);

    /// <summary>Whether a mod has written its class: it draws and updates itself.</summary>
    private bool OfAMod => GetType().Assembly != typeof(GUIComponent).Assembly;

    /// <summary>Updates the controls mods have written themselves, from the outside to the inside, and lets them draw.</summary>
    internal void Go(float deltaTime, Action<GUIComponent, SpriteBatch> drawn)
    {
        if (!Visible) { return; }
        if (OfAMod)
        {
            Sim.Guard(() => Update(deltaTime), $"the update of {GetType().Name}");
            SpriteBatch batch = new();
            Sim.Guard(() => Draw(batch), $"the picture of {GetType().Name}");
            drawn(this, batch);
        }
        foreach (var child in children.ToList()) { child.Go(deltaTime, drawn); }
    }
    public GUIComponent? FindChild(object userData, bool recursive = false) =>
        (recursive ? GetAllChildren() : Children).FirstOrDefault(c => Equals(c.UserData, userData));
    public GUIComponent? FindChild(Func<GUIComponent, bool> predicate, bool recursive = false) =>
        (recursive ? GetAllChildren() : Children).FirstOrDefault(predicate);
    public virtual void Flash(
        Color? color = null, float flashDuration = 1.5f, bool useRectangleFlash = false, bool useCircularFlash = false,
        Vector2? flashRectInflate = null) { }
}

public class GUIFrame : GUIComponent
{
    public GUIFrame(RectTransform rectT, string style = "", Color? color = null) : base("Frame", rectT, style)
    {
        if (color is { } own) { Color = own; }
    }
    internal GUIFrame(int number, RectTransform place) : base(number, place) { }
    /// <summary>A part of another control, which it stands for.</summary>
    internal GUIFrame(GUIComponent of) : base(of) { }
}

public class GUILayoutGroup : GUIComponent
{
    /// <summary>One the interface has made: the buttons of the pause menu.</summary>
    internal GUILayoutGroup(int number, RectTransform place) : base(number, place) { }

    public GUILayoutGroup(RectTransform rectT, bool isHorizontal = false, Anchor childAnchor = Anchor.TopLeft) :
        base("Group", rectT, null, isHorizontal) { }

    public int AbsoluteSpacing { set => Set("absolute_spacing", value); }
    public float RelativeSpacing { set => Set("relative_spacing", value); }
    public bool Stretch { set => Set("stretch", value); }
}

public class GUITextBlock : GUIComponent
{
    public bool Wrap;

    public GUITextBlock(
        RectTransform rectT, RichString text, Color? textColor = null, GUIFont? font = null,
        Alignment textAlignment = Alignment.Left, bool wrap = false, string style = "", Color? color = null) :
        base("Text", rectT, style, text?.ToString(), textColor is { } c ? Parts(c) : null, font?.Name, textAlignment.ToString(), wrap)
    {
        Wrap = wrap;
        if (color is { } own) { Color = own; }
    }
    /// <summary>The label of another control, which it stands for.</summary>
    internal GUITextBlock(GUIComponent of) : base(of) { }

    public RichString Text
    {
        get => Sim.Text(Get("text"));
        set => Set("text", value?.ToString());
    }
    public Alignment TextAlignment { set => Set("align", value.ToString()); }
    public Color TextColor
    {
        get => textColor;
        set => Set("text_color", Parts(textColor = value));
    }
    private Color textColor = Color.White;
    public bool AutoScaleHorizontal { get; set; }

    public void OverrideTextColor(Color color) => TextColor = color;
    public void CalculateHeightFromText(int padding = 0, bool removeExtraSpacing = false) => Set("fit_height", padding);
}

public class GUIButton : GUIComponent
{
    public delegate bool OnClickedHandler(GUIButton button, object? obj);
    public OnClickedHandler? OnClicked;
    private GUITextBlock? label;

    public GUIButton(RectTransform rectT, Alignment textAlignment = Alignment.Center, string style = "", Color? color = null) :
        this(rectT, LocalizedString.EmptyString, textAlignment, style, color) { }
    public GUIButton(
        RectTransform rectT, LocalizedString text, Alignment textAlignment = Alignment.Center, string style = "",
        Color? color = null) : base("Button", rectT, style, text?.Value, textAlignment.ToString())
    {
        if (color is { } own) { Color = own; }
    }
    internal GUIButton(int number, RectTransform place) : base(number, place) { }

    public GUITextBlock TextBlock => label ??= new(this);
    public LocalizedString Text
    {
        get => Sim.Text(Get("text"));
        set => Set("text", value?.Value);
    }

    internal override void Done(string deed, object? value)
    {
        if (deed == "clicked") { OnClicked?.Invoke(this, UserData); }
    }
}

public class GUITickBox : GUIComponent
{
    public delegate bool OnSelectedHandler(GUITickBox obj);
    public OnSelectedHandler? OnSelected;
    private GUITextBlock? label;

    public GUITickBox(RectTransform rectT, LocalizedString label, GUIFont? font = null, string style = "") :
        base("TickBox", rectT, style, label?.Value, font?.Name) { }

    public GUITextBlock TextBlock => label ??= new(this);
    /// <summary>The square; it is drawn with the whole.</summary>
    public GUIFrame Box => box ??= new(this);
    private GUIFrame? box;
    public Color TextColor
    {
        get => TextBlock.TextColor;
        set => TextBlock.TextColor = value;
    }
    public void SetSelected(bool selected, bool callOnSelected = true)
    {
        Selected = selected;
        if (callOnSelected) { OnSelected?.Invoke(this); }
    }

    internal override void Done(string deed, object? value)
    {
        if (deed == "ticked") { OnSelected?.Invoke(this); }
    }
}

public class GUIScrollBar : GUIComponent
{
    public delegate bool OnMovedHandler(GUIScrollBar scrollBar, float barScroll);
    public OnMovedHandler? OnMoved;

    public GUIScrollBar(RectTransform rectT, float barSize = 1, Color? color = null, string style = "", bool? isHorizontal = null) :
        base("Slider", rectT, style) { }
    /// <summary>That of a list.</summary>
    internal GUIScrollBar(GUIListBox of) : base(of.Number, new RectTransform(Vector2.One, null)) { }

    public float BarScroll
    {
        get => Sim.Number(Get("value"));
        set => Set("value", value);
    }

    internal override void Done(string deed, object? value)
    {
        if (deed == "moved") { OnMoved?.Invoke(this, BarScroll); }
    }
}

public class GUIListBox : GUIComponent
{
    public enum Force { Yes, No }
    public enum AutoScroll { Enabled, Disabled }
    public enum TakeKeyBoardFocus { Yes, No }

    public delegate bool OnSelectedHandler(GUIComponent component, object? obj);
    public OnSelectedHandler? OnSelected;
    private GUIComponent? chosen;

    public GUIListBox(
        RectTransform rectT, bool isHorizontal = false, Color? color = null, string style = "",
        bool isScrollBarOnDefaultSide = true, bool useMouseDownToSelect = false) : base("List", rectT, style)
    {
        Content = new((int)Sim.Number(Get("content")), new RectTransform(Vector2.One, rectT));
        ScrollBar = new(this);
    }

    public GUIFrame Content { get; }
    public GUIScrollBar ScrollBar { get; }
    public bool AutoHideScrollBar { get; set; } = true;
    public object? SelectedData => chosen?.UserData;
    public int Spacing { set => Set("absolute_spacing", value); }
    public Vector4 Padding { get; set; }

    public bool Select(object? userData, Force force = Force.No, AutoScroll autoScroll = AutoScroll.Enabled)
    {
        chosen = Content.Children.FirstOrDefault(c => Equals(c.UserData, userData));
        return chosen is not null;
    }
    public void UpdateScrollBarSize() { }
}

public delegate void TextBoxEvent(GUITextBox sender, Keys key);

public class GUITextBox : GUIComponent
{
    public delegate bool OnEnterHandler(GUITextBox textBox, string text);
    public delegate bool OnTextChangedHandler(GUITextBox textBox, string text);

    public OnEnterHandler? OnEnterPressed;
    public event OnTextChangedHandler? OnTextChanged;
    public event TextBoxEvent? OnSelected;
    public event TextBoxEvent? OnDeselected;

    public GUITextBox(
        RectTransform rectT, string text = "", Color? textColor = null, GUIFont? font = null,
        Alignment textAlignment = Alignment.Left, bool wrap = false, string style = "", Color? color = null,
        bool createClearButton = false, bool createPenIcon = true) :
        base("TextBox", rectT, style, text, textColor is { } c ? Parts(c) : null, font?.Name, textAlignment.ToString(), wrap) { }

    public string Text
    {
        get => Sim.Text(Get("text"));
        set => Set("text", value);
    }
    public string WrappedText => Text;
    /// <summary>Whether dots are shown for what is typed.</summary>
    public bool Censor
    {
        get => censor;
        set => Set("censor", censor = value);
    }
    private bool censor;
    // The box puts the caret behind what is typed by itself.
    public int CaretIndex { get; set; }
    public Vector2 CaretScreenPos => Sim.Point(Get("caret"));

    internal override void Done(string deed, object? value)
    {
        switch (deed)
        {
            case "typed":
                CaretIndex = Text.Length;
                OnTextChanged?.Invoke(this, Text);
                break;
            case "entered":
                OnEnterPressed?.Invoke(this, Text);
                break;
            case "focused":
                OnSelected?.Invoke(this, default);
                break;
            default:
                break;
        }
    }
}

public class GUINumberInput : GUIComponent
{
    public enum ButtonVisibility { Automatic, Manual, ForceVisible, ForceHidden }
    public delegate void OnValueChangedHandler(GUINumberInput numberInput);
    public OnValueChangedHandler? OnValueChanged;

    /// <summary>By how much its buttons change it; 0: by a hundredth of the range.</summary>
    public float ValueStep;
    private readonly NumberType type;

    public GUINumberInput(
        RectTransform rectT, NumberType inputType, string style = "", Alignment textAlignment = Alignment.Center,
        float? relativeButtonAreaWidth = null, ButtonVisibility buttonVisibility = ButtonVisibility.Automatic,
        (GUIButton PlusButton, GUIButton MinusButton)? customPlusMinusButtons = null) :
        base("Number", rectT, style, inputType == NumberType.Int) => type = inputType;

    public float FloatValue
    {
        get => Sim.Number(Get("value"));
        set
        {
            Set("step", ValueStep);
            Set("value", value);
        }
    }
    public int IntValue
    {
        get => (int)MathF.Round(FloatValue);
        set => FloatValue = value;
    }
    public float? MinValueFloat { set => Set("min", value); }
    public float? MaxValueFloat { set => Set("max", value); }
    public int? MinValueInt { set => Set("min", value); }
    public int? MaxValueInt { set => Set("max", value); }

    internal override void Done(string deed, object? value)
    {
        if (deed == "moved") { OnValueChanged?.Invoke(this); }
    }
}

/// <summary>Moves what it belongs to when it is dragged. Windows of mods stay where they are here.</summary>
public class GUIDragHandle : GUIComponent
{
    public GUIDragHandle(RectTransform rectT, RectTransform elementToMove, string style = "GUIDragIndicator") :
        base("Frame", rectT, null) => Visible = false;
}

public class GUIMessageBox : GUIComponent
{
    public enum Type { Default, InGame, Vote, Hint, Tutorial, Warning }

    public bool DrawOnTop;
    private readonly GUILayoutGroup? content;

    public GUIMessageBox(
        LocalizedString headerText, LocalizedString text, Vector2? relativeSize = null, Point? minSize = null,
        Type type = Type.Default) : this(headerText, text, [TextManager.Get("OK")], relativeSize, minSize, type: type)
    {
        Buttons[0].OnClicked = (_, _) =>
        {
            Close();
            return true;
        };
    }

    public GUIMessageBox(
        RichString headerText, RichString text, LocalizedString[] buttons, Vector2? relativeSize = null,
        Point? minSize = null, Alignment textAlignment = Alignment.TopLeft, Type type = Type.Default, string tag = "",
        Sprite? icon = null, string iconStyle = "", Sprite? backgroundIcon = null, Func<bool>? autoCloseCondition = null,
        bool hideCloseButton = false) :
        base("MessageBox", new RectTransform(Vector2.One, null), null, headerText?.ToString(), text?.ToString(),
            buttons.Select(b => (object?)b.Value).ToArray())
    {
        var numbers = Get("children") as object?[] ?? [];
        Buttons = numbers.Select(n => new GUIButton((int)Sim.Number(n), new RectTransform(Vector2.One, RectTransform))).ToList();
        Text = new(this);
    }

    public List<GUIButton> Buttons { get; }
    public GUITextBlock Text { get; }
    /// <summary>For more than a text and buttons. It is not shown yet.</summary>
    public GUILayoutGroup Content => content ?? new(new RectTransform(Vector2.One, RectTransform));

    public void Close() => Sim.Ask("gui.remove", Number);
}

public class Sprite { }

public static class GUI
{
    public static GUICanvas Canvas => GUICanvas.Instance;
    public static bool PauseMenuOpen => Sim.Flag(Sim.Ask("gui.pause_open"));
    public static GUIFrame? PauseMenu { get; internal set; }

    public static void TogglePauseMenu() => Sim.Ask("gui.toggle_pause");

    public static bool HideCursor;
    public static GUIComponent? MouseOn => null;
    public static float Scale => Sim.Number(Sim.Ask("gui.scale"));
    public static int IntScale(float f) => (int)(f * Scale);
    public static float xScale => Scale;
    public static float yScale => Scale;

    // Lines and boxes are drawn as filled shapes: a stroke without a picture is one pixel, made larger.
    private static void Fill(SpriteBatch sb, Vector2 at, Vector2 size, Color color, float depth, float rotation = 0.0f, Vector2 origin = default) =>
        sb.Add(new(null, at, null, color, rotation, origin, size, SpriteEffects.None, depth));

    public static void DrawLine(SpriteBatch sb, Vector2 start, Vector2 end, Color clr, float depth = 0.0f, float width = 1)
    {
        var way = end - start;
        Fill(sb, start, new(way.Length(), MathF.Max(1.0f, (int)width)), clr, depth, MathF.Atan2(way.Y, way.X), new(0.0f, 0.5f));
    }

    public static void DrawFilledRectangle(SpriteBatch sb, RectangleF rect, Color clr, float depth = 0.0f) =>
        Fill(sb, rect.Location, rect.Size, clr, depth);
    public static void DrawFilledRectangle(SpriteBatch sb, Vector2 start, Vector2 size, Color clr, float depth = 0.0f) =>
        Fill(sb, start, size, clr, depth);

    public static void DrawRectangle(
        SpriteBatch sb, Vector2 start, Vector2 size, Color clr, bool isFilled = false, float depth = 0.0f, float thickness = 1)
    {
        if (size.X < 0.0f) { (start.X, size.X) = (start.X + size.X, -size.X); }
        if (size.Y < 0.0f) { (start.Y, size.Y) = (start.Y + size.Y, -size.Y); }
        if (isFilled)
        {
            Fill(sb, start, size, clr, depth);
            return;
        }
        Fill(sb, start, new(size.X, thickness), clr, depth);
        Fill(sb, new(start.X, start.Y + size.Y - thickness), new(size.X, thickness), clr, depth);
        Fill(sb, new(start.X, start.Y + thickness), new(thickness, size.Y - thickness * 2.0f), clr, depth);
        Fill(sb, new(start.X + size.X - thickness, start.Y + thickness), new(thickness, size.Y - thickness * 2.0f), clr, depth);
    }
    public static void DrawRectangle(
        SpriteBatch sb, Rectangle rect, Color clr, bool isFilled = false, float depth = 0.0f, float thickness = 1) =>
        DrawRectangle(sb, new Vector2(rect.X, rect.Y), new Vector2(rect.Width, rect.Height), clr, isFilled, depth, thickness);

    public static void DrawString(
        SpriteBatch sb, Vector2 pos, string text, Color color, Color? backgroundColor = null, int backgroundPadding = 0, GUIFont? font = null,
        ForceUpperCase forceUpperCase = ForceUpperCase.Inherit)
    {
        font ??= GUIStyle.Font;
        if (backgroundColor is { } behind)
        {
            Vector2 pad = new(backgroundPadding);
            Fill(sb, pos - pad, font.MeasureString(text) + pad * 2.0f, behind, 0.0f);
        }
        font.DrawString(sb, text, pos, color);
    }

    /// <summary>A picture of a disc or a ring, white.</summary>
    public static Texture2D CreateCircle(int radius, bool filled = false)
    {
        var size = radius * 2 + 2;
        var colors = new Color[size * size];
        for (var y = 0; y < size; y++)
        {
            for (var x = 0; x < size; x++)
            {
                var (dx, dy) = (x + 0.5f - size / 2.0f, y + 0.5f - size / 2.0f);
                var away = MathF.Sqrt(dx * dx + dy * dy);
                var there = filled ? radius + 0.5f - away : 1.0f - MathF.Abs(away - radius);
                var part = (byte)(255.0f * MathHelper.Clamp(there, 0.0f, 1.0f));
                colors[y * size + x] = new(part, part, part, part);
            }
        }
        Texture2D made = new(GameMain.Instance.GraphicsDevice, size, size);
        made.SetData(colors);
        return made;
    }
}

/// <summary>Shapes made of lines.</summary>
public static class ShapeExtensions
{
    public static void DrawCircle(this SpriteBatch spriteBatch, Vector2 center, float radius, int sides, Color color, float thickness = 1f)
    {
        var before = center + new Vector2(radius, 0.0f);
        for (var i = 1; i <= sides; i++)
        {
            var next = center + MathUtils.RotatedUnitXRadians(MathHelper.TwoPi * i / sides) * radius;
            GUI.DrawLine(spriteBatch, before, next, color, 0.0f, thickness);
            before = next;
        }
    }
    public static void DrawLine(this SpriteBatch spriteBatch, Vector2 point1, Vector2 point2, Color color, float thickness = 1f) =>
        GUI.DrawLine(spriteBatch, point1, point2, color, 0.0f, thickness);
}
