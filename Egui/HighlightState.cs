namespace Egui;

public static partial class HighlightStateExtensions
{
    /// <summary>
    /// Gets the state for something the user may be hovering or interacting with.<br/>
    ///
    /// <paramref name="active"/> means the user is interacting with it right now, e.g. pressing or dragging it.
    /// Being active takes precedence over being hovered.
    /// </summary>
    public static HighlightState New(bool hovered, bool active) => active ? HighlightState.Active : hovered ? HighlightState.Hovered : HighlightState.Idle;
}
