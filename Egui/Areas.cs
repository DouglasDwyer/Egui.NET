using System.Collections.Immutable;

namespace Egui;

public partial record struct Areas
{
    /// <summary>
    /// All the child layers of the given layer.
    /// </summary>
    public readonly ImmutableArray<LayerId> ChildLayers(LayerId layerId)
    {
        return EguiMarshal.Call<Areas, LayerId, ImmutableArray<LayerId>>(EguiFn.egui_memory_Areas_child_layers, this, layerId);
    }

    /// <summary>
    /// All layers that were visible last frame, or are visible this frame.
    /// </summary>
    public readonly ImmutableArray<LayerId> VisibleLayerIds
    {
        get => EguiMarshal.Call<Areas, ImmutableArray<LayerId>>(EguiFn.egui_memory_Areas_visible_layer_ids, this);
    }
}
